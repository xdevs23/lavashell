// SPDX-License-Identifier: GPL-3.0-only
use super::{DescriptorError, DescriptorKind, DescriptorResource, DescriptorSet, SampledLayout};
use crate::{Buffer, BufferUse, Error, ImageView, RenderTarget, Sampler};
use ash::vk;
use std::sync::Arc;

pub struct DescriptorWrites<'set> {
    set: &'set DescriptorSet,
    pending: Vec<PendingWrite>,
}

enum PendingInfo {
    Buffer(vk::DescriptorBufferInfo),
    Image(vk::DescriptorImageInfo),
}

struct PendingWrite {
    binding: u32,
    kind: DescriptorKind,
    info: PendingInfo,
    resource: DescriptorResource,
}

impl PendingWrite {
    fn vk_write(&self, set: vk::DescriptorSet) -> vk::WriteDescriptorSet<'_> {
        let write = vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(self.binding)
            .descriptor_type(self.kind.descriptor_type());
        match &self.info {
            PendingInfo::Buffer(info) => write.buffer_info(std::slice::from_ref(info)),
            PendingInfo::Image(info) => write.image_info(std::slice::from_ref(info)),
        }
    }
}

impl DescriptorSet {
    pub fn write_storage_buffer(
        &mut self,
        binding: u32,
        buffer: &Arc<Buffer>,
    ) -> Result<(), Error> {
        let pending = self.prepare_storage_buffer(binding, buffer)?;
        self.apply_one(pending);
        Ok(())
    }

    pub fn write_sampled_image(
        &mut self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        let pending = self.prepare_sampled_image(binding, view, layout)?;
        self.apply_one(pending);
        Ok(())
    }

    pub fn write_combined_image(
        &mut self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        let pending = self.prepare_combined_image(binding, view, layout)?;
        self.apply_one(pending);
        Ok(())
    }

    pub fn write_render_target(
        &mut self,
        binding: u32,
        target: &RenderTarget,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        self.write_sampled_image(binding, &ImageView::new(target.image())?, layout)
    }

    pub fn write_sampler(&mut self, binding: u32, sampler: &Arc<Sampler>) -> Result<(), Error> {
        let pending = self.prepare_sampler(binding, sampler)?;
        self.apply_one(pending);
        Ok(())
    }

    pub fn write_batch(
        &mut self,
        build: impl FnOnce(&mut DescriptorWrites<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut writes = DescriptorWrites {
            set: self,
            pending: Vec::new(),
        };
        build(&mut writes)?;
        let pending = writes.pending;
        if pending.is_empty() {
            return Ok(());
        }
        let vk_writes: Vec<_> = (pending.iter())
            .map(|entry| entry.vk_write(self.handle))
            .collect();
        self.update_driver(&vk_writes);
        self.resources.extend(
            pending
                .into_iter()
                .map(|entry| (entry.binding, entry.resource)),
        );
        Ok(())
    }

    fn prepare_storage_buffer(
        &self,
        binding: u32,
        buffer: &Arc<Buffer>,
    ) -> Result<PendingWrite, Error> {
        buffer.require_use(BufferUse::Storage)?;
        let device = &self.pool.layout.device;
        device.require_same_device(buffer.device())?;
        let maximum = device
            .physical_device()
            .properties()
            .limits
            .max_storage_buffer_range;
        let size = buffer.size();
        if size.get() > u64::from(maximum) {
            return Err(DescriptorError::StorageRange { size, maximum }.into());
        }
        self.require_binding(binding, DescriptorKind::StorageBuffer)?;
        Ok(PendingWrite {
            binding,
            kind: DescriptorKind::StorageBuffer,
            info: PendingInfo::Buffer(
                vk::DescriptorBufferInfo::default()
                    .buffer(buffer.handle())
                    .range(size.get()),
            ),
            resource: DescriptorResource::Buffer(buffer.clone()),
        })
    }

    fn prepare_sampled_image(
        &self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<PendingWrite, Error> {
        if view.conversion().is_some() {
            return Err(DescriptorError::Conversion(binding).into());
        }
        self.prepare_image(binding, view, layout, DescriptorKind::SampledImage)
    }

    fn prepare_combined_image(
        &self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<PendingWrite, Error> {
        if !self.layout().converts_as(view) {
            return Err(DescriptorError::Conversion(binding).into());
        }
        self.prepare_image(binding, view, layout, DescriptorKind::CombinedImageSampler)
    }

    fn prepare_image(
        &self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
        kind: DescriptorKind,
    ) -> Result<PendingWrite, Error> {
        let image = view.image();
        image.require_usage(vk::ImageUsageFlags::SAMPLED)?;
        self.pool
            .layout
            .device
            .require_same_device(image.device())?;
        self.require_binding(binding, kind)?;
        Ok(PendingWrite {
            binding,
            kind,
            info: PendingInfo::Image(
                vk::DescriptorImageInfo::default()
                    .image_view(view.handle())
                    .image_layout(layout.layout()),
            ),
            resource: DescriptorResource::Image(view.clone(), layout),
        })
    }

    fn prepare_sampler(&self, binding: u32, sampler: &Arc<Sampler>) -> Result<PendingWrite, Error> {
        self.pool
            .layout
            .device
            .require_same_device(sampler.device())?;
        self.require_binding(binding, DescriptorKind::Sampler)?;
        Ok(PendingWrite {
            binding,
            kind: DescriptorKind::Sampler,
            info: PendingInfo::Image(vk::DescriptorImageInfo::default().sampler(sampler.handle())),
            resource: DescriptorResource::Sampler {
                _kept_alive: sampler.clone(),
            },
        })
    }

    fn require_binding(&self, binding: u32, kind: DescriptorKind) -> Result<(), Error> {
        if self.layout().binding(binding).map(|(declared, _)| declared) != Some(kind) {
            return Err(DescriptorError::Binding { binding, kind }.into());
        }
        Ok(())
    }

    fn apply_one(&mut self, pending: PendingWrite) {
        let write = pending.vk_write(self.handle);
        self.update_driver(&[write]);
        self.resources.extend([(pending.binding, pending.resource)]);
    }

    fn update_driver(&mut self, writes: &[vk::WriteDescriptorSet<'_>]) {
        let device = self.pool.layout.device.ash();
        // SAFETY: ash 0.38 offers vkUpdateDescriptorSets only as an unsafe function. The set and every resource belong
        // to the device, and the layout declares every binding with its write kind. Only the immutable sampler of the
        // layout declares a combined image sampler, and every view written to it converts as that sampler does. Every
        // view written to a sampled image has no conversion. A recording binds a set only through an
        // `Arc`, and `&mut self` shows that no `Arc` of the set exists, so no pending command uses the set.
        unsafe { device.update_descriptor_sets(writes, &[]) };
    }
}

impl DescriptorWrites<'_> {
    pub fn sampled_image(
        &mut self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        self.pending
            .push(self.set.prepare_sampled_image(binding, view, layout)?);
        Ok(())
    }

    pub fn combined_image(
        &mut self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        self.pending
            .push(self.set.prepare_combined_image(binding, view, layout)?);
        Ok(())
    }

    pub fn sampler(&mut self, binding: u32, sampler: &Arc<Sampler>) -> Result<(), Error> {
        self.pending
            .push(self.set.prepare_sampler(binding, sampler)?);
        Ok(())
    }
}

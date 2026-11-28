// SPDX-License-Identifier: GPL-3.0-only
use crate::error::next_step_after;
use crate::{Buffer, BufferUse, Device, Error, ImageView, Sampler, ShaderStages};
use ash::vk;
use lavashell_actor::lock_ignoring_poison;
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::{Arc, Mutex};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DescriptorKind {
        StorageBuffer,
        SampledImage,
        Sampler,
    }

    pub(crate) const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampledLayout {
    ShaderReadOnly,
    General,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DescriptorBinding {
    pub binding: u32,
    pub kind: DescriptorKind,
    pub stages: ShaderStages,
}

#[derive(Debug, thiserror::Error)]
pub enum DescriptorError {
    #[error("the set layout declares binding {0} twice")]
    DuplicateBinding(u32),
    #[error("cannot create a descriptor set layout")]
    CreateLayout(#[source] vk::Result),
    #[error("cannot create a descriptor pool")]
    CreatePool(#[source] vk::Result),
    #[error("cannot allocate a descriptor set")]
    Allocate(#[source] vk::Result),
    #[error("the driver allocated no descriptor set")]
    NoSet,
    #[error("the set layout lacks binding {binding} of {kind:?}")]
    Binding { binding: u32, kind: DescriptorKind },
    #[error(
        "a storage buffer of {size} bytes is larger than the {maximum} bytes that the device binds"
    )]
    StorageRange { size: NonZeroU64, maximum: u32 },
}

pub struct DescriptorSetLayout {
    device: Arc<Device>,
    handle: vk::DescriptorSetLayout,
    bindings: BTreeMap<u32, (DescriptorKind, ShaderStages)>,
}

pub struct DescriptorPool {
    handle: Mutex<vk::DescriptorPool>,
    layout: Arc<DescriptorSetLayout>,
}

pub struct DescriptorSet {
    handle: vk::DescriptorSet,
    pool: Arc<DescriptorPool>,
    resources: BTreeMap<u32, DescriptorResource>,
}

pub(crate) enum DescriptorResource {
    Buffer(Arc<Buffer>),
    Image(Arc<ImageView>, SampledLayout),
    Sampler { _kept_alive: Arc<Sampler> },
}

impl DescriptorKind {
    const fn descriptor_type(self) -> vk::DescriptorType {
        match self {
            Self::StorageBuffer => vk::DescriptorType::STORAGE_BUFFER,
            Self::SampledImage => vk::DescriptorType::SAMPLED_IMAGE,
            Self::Sampler => vk::DescriptorType::SAMPLER,
        }
    }

    pub(crate) const fn limits(self, limits: &vk::PhysicalDeviceLimits) -> (u32, u32) {
        match self {
            Self::StorageBuffer => (
                limits.max_per_stage_descriptor_storage_buffers,
                limits.max_descriptor_set_storage_buffers,
            ),
            Self::SampledImage => (
                limits.max_per_stage_descriptor_sampled_images,
                limits.max_descriptor_set_sampled_images,
            ),
            Self::Sampler => (
                limits.max_per_stage_descriptor_samplers,
                limits.max_descriptor_set_samplers,
            ),
        }
    }
}

impl SampledLayout {
    pub(crate) const fn layout(self) -> vk::ImageLayout {
        match self {
            Self::ShaderReadOnly => vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            Self::General => vk::ImageLayout::GENERAL,
        }
    }
}

impl DescriptorSetLayout {
    pub fn new(
        device: &Arc<Device>,
        bindings: &[DescriptorBinding],
    ) -> Result<Arc<Self>, DescriptorError> {
        let mut declared = BTreeMap::new();
        if let Some(twice) = (bindings.iter()).find(|binding| {
            declared
                .insert(binding.binding, (binding.kind, binding.stages))
                .is_some()
        }) {
            return Err(DescriptorError::DuplicateBinding(twice.binding));
        }
        let bindings = (bindings.iter())
            .map(|binding| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(binding.binding)
                    .descriptor_type(binding.kind.descriptor_type())
                    .descriptor_count(1)
                    .stage_flags(binding.stages.flags())
            })
            .collect::<Vec<_>>();
        let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        // SAFETY: ash 0.38 offers vkCreateDescriptorSetLayout only as an unsafe function. The device exists as long as
        // its `Arc`. Each binding number appears once, and each binding has one descriptor and no immutable sampler.
        let handle = unsafe { device.ash().create_descriptor_set_layout(&info, None) }
            .map_err(DescriptorError::CreateLayout)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            bindings: declared,
        }))
    }

    #[must_use]
    pub fn handle(&self) -> vk::DescriptorSetLayout {
        self.handle
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }

    pub(crate) fn binding(&self, binding: u32) -> Option<(DescriptorKind, ShaderStages)> {
        self.bindings.get(&binding).copied()
    }

    pub(crate) fn bindings(&self) -> impl Iterator<Item = (DescriptorKind, ShaderStages)> + '_ {
        self.bindings.values().copied()
    }
}

impl Drop for DescriptorSetLayout {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyDescriptorSetLayout only as an unsafe function. The layout belongs to the
        // device. Pools and pipeline layouts made from it have an `Arc` of it.
        unsafe {
            (self.device.ash()).destroy_descriptor_set_layout(self.handle, None);
        };
    }
}

impl DescriptorPool {
    pub fn new(
        layout: &Arc<DescriptorSetLayout>,
        sets: NonZeroU32,
    ) -> Result<Arc<Self>, DescriptorError> {
        let sizes = (layout.bindings.values())
            .map(|(kind, _)| {
                vk::DescriptorPoolSize::default()
                    .ty(kind.descriptor_type())
                    .descriptor_count(sets.get())
            })
            .collect::<Vec<_>>();
        let info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(sets.get())
            .pool_sizes(&sizes);
        let device = &layout.device;
        // SAFETY: ash 0.38 offers vkCreateDescriptorPool only as an unsafe function. The device exists as long as the
        // `Arc` of the layout. The pool has room for `sets` sets, which is above zero, with every binding of the layout
        // once per set.
        let handle = unsafe { device.ash().create_descriptor_pool(&info, None) }
            .map_err(DescriptorError::CreatePool)?;
        Ok(Arc::new(Self {
            handle: Mutex::new(handle),
            layout: layout.clone(),
        }))
    }

    pub fn allocate(self: &Arc<Self>) -> Result<DescriptorSet, DescriptorError> {
        let layouts = [self.layout.handle];
        let sets = self.with_pool(|pool| {
            let info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            // SAFETY: ash 0.38 offers vkAllocateDescriptorSets only as an unsafe function. The pool and its layout
            // belong to the device. The lock around the pool blocks every other allocation and free from it.
            unsafe { self.layout.device.ash().allocate_descriptor_sets(&info) }
        });
        let handle = (sets.map_err(DescriptorError::Allocate)?.first().copied())
            .ok_or(DescriptorError::NoSet)?;
        Ok(DescriptorSet {
            handle,
            pool: self.clone(),
            resources: BTreeMap::new(),
        })
    }

    fn with_pool<T>(&self, use_pool: impl FnOnce(vk::DescriptorPool) -> T) -> T {
        let pool = lock_ignoring_poison(&self.handle);
        use_pool(*pool)
    }
}

impl Drop for DescriptorPool {
    fn drop(&mut self) {
        let pool = *self
            .handle
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: ash 0.38 offers vkDestroyDescriptorPool only as an unsafe function. The pool belongs to the device.
        // Every set allocated from the pool has an `Arc` of it, so no set is left when it drops.
        unsafe { (self.layout.device.ash()).destroy_descriptor_pool(pool, None) };
    }
}

impl DescriptorSet {
    #[must_use]
    pub fn handle(&self) -> vk::DescriptorSet {
        self.handle
    }

    #[must_use]
    pub fn layout(&self) -> &Arc<DescriptorSetLayout> {
        &self.pool.layout
    }

    pub fn write_storage_buffer(
        &mut self,
        binding: u32,
        buffer: &Arc<Buffer>,
    ) -> Result<(), Error> {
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
        let info = [vk::DescriptorBufferInfo::default()
            .buffer(buffer.handle())
            .range(vk::WHOLE_SIZE)];
        let write = vk::WriteDescriptorSet::default().buffer_info(&info);
        let resource = DescriptorResource::Buffer(buffer.clone());
        self.update(binding, DescriptorKind::StorageBuffer, write, resource)
    }

    pub fn write_sampled_image(
        &mut self,
        binding: u32,
        view: &Arc<ImageView>,
        layout: SampledLayout,
    ) -> Result<(), Error> {
        let image = view.image();
        image.require_usage(vk::ImageUsageFlags::SAMPLED)?;
        self.pool
            .layout
            .device
            .require_same_device(image.device())?;
        let info = [vk::DescriptorImageInfo::default()
            .image_view(view.handle())
            .image_layout(layout.layout())];
        let write = vk::WriteDescriptorSet::default().image_info(&info);
        let resource = DescriptorResource::Image(view.clone(), layout);
        self.update(binding, DescriptorKind::SampledImage, write, resource)
    }

    pub fn write_sampler(&mut self, binding: u32, sampler: &Arc<Sampler>) -> Result<(), Error> {
        self.pool
            .layout
            .device
            .require_same_device(sampler.device())?;
        let info = [vk::DescriptorImageInfo::default().sampler(sampler.handle())];
        let write = vk::WriteDescriptorSet::default().image_info(&info);
        let resource = DescriptorResource::Sampler {
            _kept_alive: sampler.clone(),
        };
        self.update(binding, DescriptorKind::Sampler, write, resource)
    }

    pub(crate) fn resources(&self) -> &BTreeMap<u32, DescriptorResource> {
        &self.resources
    }

    pub(crate) fn unwritten_binding(&self) -> Option<u32> {
        (self.pool.layout.bindings.keys())
            .find(|binding| !self.resources.contains_key(binding))
            .copied()
    }

    fn update(
        &mut self,
        binding: u32,
        kind: DescriptorKind,
        write: vk::WriteDescriptorSet<'_>,
        resource: DescriptorResource,
    ) -> Result<(), Error> {
        if self.layout().binding(binding).map(|(declared, _)| declared) != Some(kind) {
            return Err(DescriptorError::Binding { binding, kind }.into());
        }
        let write = write
            .dst_set(self.handle)
            .dst_binding(binding)
            .descriptor_type(kind.descriptor_type());
        let device = self.pool.layout.device.ash();
        // SAFETY: ash 0.38 offers vkUpdateDescriptorSets only as an unsafe function. The set and the resource belong
        // to the device, and the layout declares the binding with this kind. A recording binds a set only through an
        // `Arc`, and `&mut self` shows that no `Arc` of the set exists, so no pending command uses the set.
        unsafe { device.update_descriptor_sets(&[write], &[]) };
        let _replaced_resource = self.resources.insert(binding, resource);
        Ok(())
    }
}

impl Drop for DescriptorSet {
    fn drop(&mut self) {
        let freed = self.pool.with_pool(|pool| {
            // SAFETY: ash 0.38 offers vkFreeDescriptorSets only as an unsafe function. The set was allocated from this
            // pool, which was created with FREE_DESCRIPTOR_SET. Recordings that bind the set have an `Arc` of it until
            // their submissions complete, so no pending command uses it. The lock around the pool blocks every other
            // allocation and free from it.
            unsafe { (self.pool.layout.device.ash()).free_descriptor_sets(pool, &[self.handle]) }
        });
        if let Err(error) = freed {
            log::error!("cannot free a descriptor set: {error}");
        }
    }
}

impl NamesNextStep for DescriptorError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::CreateLayout(result) | Self::CreatePool(result) | Self::Allocate(result) => {
                next_step_after(*result)
            }
            Self::NoSet => NextStep::UpdateGraphicsDriver,
            Self::DuplicateBinding(_) | Self::Binding { .. } | Self::StorageRange { .. } => {
                NextStep::ReportTheFailure
            }
        }
    }
}

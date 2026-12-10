// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, WebGpuDrawError};
use crate::view_identity::ViewIdentity;
use lavashell_draw_shaders::{ShaderResource, TextureSlot};
use lavashell_webgpu::{
    BindGroup, BindGroupEntry, BindGroupLayout, BindingResource, Sampler, TextureView, WebGpuDevice,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(crate) struct TextureViews<'frame> {
    pub(crate) layer: Option<&'frame TextureView>,
    pub(crate) destination: Option<&'frame TextureView>,
    pub(crate) mask: Option<&'frame TextureView>,
    pub(crate) image: Option<&'frame TextureView>,
}

pub(crate) struct TextureGroups<'frame> {
    device: &'frame WebGpuDevice,
    layout: &'frame BindGroupLayout,
    blank: &'frame TextureView,
    linear_sampler: &'frame Sampler,
    written: HashMap<[ViewIdentity<'frame>; TextureSlot::ALL.len()], Rc<BindGroup>>,
}

impl<'frame> TextureViews<'frame> {
    const fn in_slot(&self, slot: TextureSlot) -> Option<&'frame TextureView> {
        match slot {
            TextureSlot::Layer => self.layer,
            TextureSlot::Destination => self.destination,
            TextureSlot::Mask => self.mask,
            TextureSlot::Image => self.image,
        }
    }
}

impl<'frame> TextureGroups<'frame> {
    pub(crate) fn new(
        device: &'frame WebGpuDevice,
        layout: &'frame BindGroupLayout,
        blank: &'frame TextureView,
        linear_sampler: &'frame Sampler,
    ) -> Self {
        Self {
            device,
            layout,
            blank,
            linear_sampler,
            written: HashMap::new(),
        }
    }

    pub(crate) fn group(
        &mut self,
        views: TextureViews<'frame>,
    ) -> Result<Rc<BindGroup>, WebGpuDrawError> {
        let bound = TextureSlot::ALL.map(|slot| views.in_slot(slot).unwrap_or(self.blank));
        let missing = match self.written.entry(bound.map(ViewIdentity)) {
            Entry::Occupied(written) => return Ok(Rc::clone(written.get())),
            Entry::Vacant(missing) => missing,
        };
        let entries: Vec<_> = (TextureSlot::ALL.into_iter().zip(bound))
            .map(|(slot, view)| BindGroupEntry {
                binding: slot.binding(),
                resource: BindingResource::TextureView(view),
            })
            .chain([BindGroupEntry {
                binding: ShaderResource::LinearSampler.binding().binding,
                resource: BindingResource::Sampler(self.linear_sampler),
            }])
            .collect();
        let group = BindGroup::new(self.device, self.layout, &entries)
            .map_err(WebGpuDrawError::at(BackendStep::BindFrameData))?;
        Ok(Rc::clone(missing.insert(Rc::new(group))))
    }
}

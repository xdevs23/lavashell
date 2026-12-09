// SPDX-License-Identifier: GPL-3.0-only
use crate::js_number::script_number;
use crate::shader::shader_visibility;
use crate::{Buffer, JsException, Sampler, ShaderStages, TextureView, WebGpuDevice, WebGpuError};
use js_sys::JsNullable;
use send_wrapper::SendWrapper;
use std::num::NonZeroU64;
use web_sys::{
    GpuBindGroup, GpuBindGroupDescriptor, GpuBindGroupEntry, GpuBindGroupLayout,
    GpuBindGroupLayoutDescriptor, GpuBindGroupLayoutEntry, GpuBufferBinding,
    GpuBufferBindingLayout, GpuBufferBindingType, GpuPipelineLayout, GpuPipelineLayoutDescriptor,
    GpuSamplerBindingLayout, GpuSamplerBindingType, GpuTextureBindingLayout, GpuTextureSampleType,
    GpuTextureViewDimension,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BufferBindingKind {
    Uniform,
    Storage,
    ReadOnlyStorage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BufferOffset {
    Fixed,
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SampledTextureKind {
    Float,
    UnfilterableFloat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SamplerBindingKind {
    Filtering,
    NonFiltering,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingLayout {
    Buffer {
        kind: BufferBindingKind,
        offset: BufferOffset,
    },
    SampledTexture(SampledTextureKind),
    Sampler(SamplerBindingKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BindGroupLayoutEntry {
    pub binding: u32,
    pub visibility: ShaderStages,
    pub layout: BindingLayout,
}

pub enum BindingResource<'a> {
    Buffer {
        buffer: &'a Buffer,
        offset: u64,
        size: NonZeroU64,
    },
    TextureView(&'a TextureView),
    Sampler(&'a Sampler),
}

pub struct BindGroupEntry<'a> {
    pub binding: u32,
    pub resource: BindingResource<'a>,
}

pub struct BindGroupLayout {
    raw: SendWrapper<GpuBindGroupLayout>,
}

pub struct BindGroup {
    raw: SendWrapper<GpuBindGroup>,
}

pub struct PipelineLayout {
    raw: SendWrapper<GpuPipelineLayout>,
}

impl BindingLayout {
    fn raw_entry(self, binding: u32, visibility: ShaderStages) -> GpuBindGroupLayoutEntry {
        let entry = GpuBindGroupLayoutEntry::new(binding, shader_visibility(visibility));
        match self {
            Self::Buffer { kind, offset } => {
                let layout = GpuBufferBindingLayout::new();
                layout.set_type(match kind {
                    BufferBindingKind::Uniform => GpuBufferBindingType::Uniform,
                    BufferBindingKind::Storage => GpuBufferBindingType::Storage,
                    BufferBindingKind::ReadOnlyStorage => GpuBufferBindingType::ReadOnlyStorage,
                });
                layout.set_has_dynamic_offset(offset == BufferOffset::Dynamic);
                entry.set_buffer(&layout);
            }
            Self::SampledTexture(kind) => {
                let layout = GpuTextureBindingLayout::new();
                layout.set_sample_type(match kind {
                    SampledTextureKind::Float => GpuTextureSampleType::Float,
                    SampledTextureKind::UnfilterableFloat => {
                        GpuTextureSampleType::UnfilterableFloat
                    }
                });
                layout.set_view_dimension(GpuTextureViewDimension::N2d);
                entry.set_texture(&layout);
            }
            Self::Sampler(kind) => {
                let layout = GpuSamplerBindingLayout::new();
                layout.set_type(match kind {
                    SamplerBindingKind::Filtering => GpuSamplerBindingType::Filtering,
                    SamplerBindingKind::NonFiltering => GpuSamplerBindingType::NonFiltering,
                });
                entry.set_sampler(&layout);
            }
        }
        entry
    }
}

impl BindingResource<'_> {
    fn raw_entry(&self, binding: u32) -> Result<GpuBindGroupEntry, WebGpuError> {
        Ok(match self {
            Self::Buffer {
                buffer,
                offset,
                size,
            } => {
                let range = GpuBufferBinding::new(buffer.raw());
                range.set_offset_f64(
                    script_number(*offset).map_err(WebGpuError::BindingRangeNumber)?,
                );
                range.set_size_f64(
                    script_number(size.get()).map_err(WebGpuError::BindingRangeNumber)?,
                );
                GpuBindGroupEntry::new_with_gpu_buffer_binding(binding, &range)
            }
            Self::TextureView(view) => {
                GpuBindGroupEntry::new_with_gpu_texture_view(binding, view.raw())
            }
            Self::Sampler(sampler) => GpuBindGroupEntry::new(binding, sampler.raw()),
        })
    }
}

impl BindGroupLayout {
    pub fn new(
        device: &WebGpuDevice,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<Self, WebGpuError> {
        let raw_entries: Vec<GpuBindGroupLayoutEntry> = (entries.iter())
            .map(|entry| entry.layout.raw_entry(entry.binding, entry.visibility))
            .collect();
        let raw = (device.raw())
            .create_bind_group_layout(&GpuBindGroupLayoutDescriptor::new(&raw_entries))
            .map_err(|thrown| WebGpuError::CreateBindGroupLayout(JsException::from(thrown)))?;
        Ok(Self {
            raw: SendWrapper::new(raw),
        })
    }
}

impl BindGroup {
    pub fn new(
        device: &WebGpuDevice,
        layout: &BindGroupLayout,
        entries: &[BindGroupEntry<'_>],
    ) -> Result<Self, WebGpuError> {
        let raw_entries = (entries.iter())
            .map(|entry| entry.resource.raw_entry(entry.binding))
            .collect::<Result<Vec<_>, _>>()?;
        let descriptor = GpuBindGroupDescriptor::new(&raw_entries, &layout.raw);
        Ok(Self {
            raw: SendWrapper::new(device.raw().create_bind_group(&descriptor)),
        })
    }

    pub(crate) fn raw(&self) -> &GpuBindGroup {
        &self.raw
    }
}

impl PipelineLayout {
    #[must_use]
    pub fn new(device: &WebGpuDevice, bind_group_layouts: &[&BindGroupLayout]) -> Self {
        let raw_layouts: Vec<JsNullable<GpuBindGroupLayout>> = (bind_group_layouts.iter())
            .map(|layout| JsNullable::wrap(GpuBindGroupLayout::clone(&layout.raw)))
            .collect();
        let descriptor = GpuPipelineLayoutDescriptor::new(&raw_layouts);
        Self {
            raw: SendWrapper::new(device.raw().create_pipeline_layout(&descriptor)),
        }
    }

    pub(crate) fn raw(&self) -> &GpuPipelineLayout {
        &self.raw
    }
}

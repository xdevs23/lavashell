// SPDX-License-Identifier: GPL-3.0-only
use crate::js_number::whole_number;
use crate::{JsException, WebGpuAcquireError};
use js_sys::{Array, ArrayTuple, JsString, Number, Object};
use std::num::NonZeroU32;
use web_sys::GpuSupportedLimits;

trait LimitValue<Reported>: Sized {
    fn from_reported(reported: Reported) -> Option<Self>;
}

impl LimitValue<u32> for u32 {
    fn from_reported(reported: u32) -> Option<Self> {
        Some(reported)
    }
}

impl LimitValue<u32> for NonZeroU32 {
    fn from_reported(reported: u32) -> Option<Self> {
        Self::new(reported)
    }
}

impl LimitValue<f64> for u64 {
    fn from_reported(reported: f64) -> Option<Self> {
        whole_number(reported)
    }
}

macro_rules! device_limits {
    ($($field:ident as $limit:ident: $value:ty = $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct DeviceLimits {
            $(pub $field: $value),+
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum DeviceLimit {
            $($limit),+
        }

        impl DeviceLimits {
            pub(crate) fn read(limits: &GpuSupportedLimits) -> Result<Self, WebGpuAcquireError> {
                Ok(Self {
                    $($field: LimitValue::from_reported(limits.$field())
                        .ok_or(WebGpuAcquireError::Limit(DeviceLimit::$limit))?),+
                })
            }
        }

        pub(crate) fn requested_limits(
            adapter: &GpuSupportedLimits,
        ) -> Result<Object<Number>, WebGpuAcquireError> {
            let entries: Array<ArrayTuple<(JsString, Number)>> = Array::from_iter_typed([$(
                ArrayTuple::new2(&JsString::from($name), &Number::from(adapter.$field()))
            ),+]);
            Object::from_entries_typed(&entries)
                .map_err(|thrown| WebGpuAcquireError::RequestedLimits(JsException::from(thrown)))
        }
    };
}

device_limits! {
    max_texture_dimension_2d as MaxTextureDimension2d: u32 = "maxTextureDimension2D",
    max_bind_groups as MaxBindGroups: u32 = "maxBindGroups",
    max_bindings_per_bind_group as MaxBindingsPerBindGroup: u32 = "maxBindingsPerBindGroup",
    max_dynamic_uniform_buffers_per_pipeline_layout as MaxDynamicUniformBuffersPerPipelineLayout: u32 = "maxDynamicUniformBuffersPerPipelineLayout",
    max_dynamic_storage_buffers_per_pipeline_layout as MaxDynamicStorageBuffersPerPipelineLayout: u32 = "maxDynamicStorageBuffersPerPipelineLayout",
    max_sampled_textures_per_shader_stage as MaxSampledTexturesPerShaderStage: u32 = "maxSampledTexturesPerShaderStage",
    max_samplers_per_shader_stage as MaxSamplersPerShaderStage: u32 = "maxSamplersPerShaderStage",
    max_storage_buffers_per_shader_stage as MaxStorageBuffersPerShaderStage: u32 = "maxStorageBuffersPerShaderStage",
    max_uniform_buffers_per_shader_stage as MaxUniformBuffersPerShaderStage: u32 = "maxUniformBuffersPerShaderStage",
    max_uniform_buffer_binding_size as MaxUniformBufferBindingSize: u64 = "maxUniformBufferBindingSize",
    max_storage_buffer_binding_size as MaxStorageBufferBindingSize: u64 = "maxStorageBufferBindingSize",
    min_uniform_buffer_offset_alignment as MinUniformBufferOffsetAlignment: NonZeroU32 = "minUniformBufferOffsetAlignment",
    min_storage_buffer_offset_alignment as MinStorageBufferOffsetAlignment: NonZeroU32 = "minStorageBufferOffsetAlignment",
    max_buffer_size as MaxBufferSize: u64 = "maxBufferSize",
    max_color_attachments as MaxColorAttachments: u32 = "maxColorAttachments",
    max_inter_stage_shader_variables as MaxInterStageShaderVariables: u32 = "maxInterStageShaderVariables",
}

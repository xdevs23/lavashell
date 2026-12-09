// SPDX-License-Identifier: GPL-3.0-only
use crate::WebGpuDevice;
use crate::flags::flag_bits;
use lavashell_enum_values::flag_set;
use send_wrapper::SendWrapper;
use web_sys::{GpuShaderModule, GpuShaderModuleDescriptor, gpu_shader_stage};

flag_set!(
    pub enum ShaderStage in ShaderStages {
        Vertex,
        Fragment,
    }
    pub const ALL;
);

impl ShaderStage {
    fn stage_bit(self) -> u32 {
        match self {
            Self::Vertex => gpu_shader_stage::VERTEX,
            Self::Fragment => gpu_shader_stage::FRAGMENT,
        }
    }
}

pub(crate) fn shader_visibility(stages: ShaderStages) -> u32 {
    flag_bits(stages, ShaderStage::stage_bit)
}

pub struct ShaderModule {
    raw: SendWrapper<GpuShaderModule>,
}

impl ShaderModule {
    #[must_use]
    pub fn from_wgsl(device: &WebGpuDevice, source: &str) -> Self {
        let descriptor = GpuShaderModuleDescriptor::new(source);
        Self {
            raw: SendWrapper::new(device.raw().create_shader_module(&descriptor)),
        }
    }

    pub(crate) fn raw(&self) -> &GpuShaderModule {
        &self.raw
    }
}

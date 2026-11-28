// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::error::VulkanDrawError;
use crate::prelude::wgsl_prelude;
use lavashell_enum_values::enum_with_values;
use lavashell_vulkan::{Device, ShaderModule, ShaderStage, ValidatedShaderWords};
use naga::front::wgsl;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderProgram {
    Draw,
    Blur,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum Brushing {
        Shape,
        Layer,
    }

    pub(crate) const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum BlurStep {
        DownsampleRows,
        DownsampleColumns,
        ConvolveRows,
        ConvolveColumns,
        Upsample,
    }

    pub(crate) const ALL;
}

impl Brushing {
    pub(crate) const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Shape, BlendRoute::SingleSource(_)) => "fs_shape_single",
            (Self::Shape, BlendRoute::DualSource(_)) => "fs_shape_dual",
            (Self::Shape, BlendRoute::DestinationRead) => "fs_shape_read",
            (Self::Layer, BlendRoute::SingleSource(_)) => "fs_layer_single",
            (Self::Layer, BlendRoute::DualSource(_)) => "fs_layer_dual",
            (Self::Layer, BlendRoute::DestinationRead) => "fs_layer_read",
        }
    }
}

impl BlurStep {
    pub(crate) const fn fragment_entry(self) -> &'static str {
        match self {
            Self::DownsampleRows => "fs_downsample_rows",
            Self::DownsampleColumns => "fs_downsample_columns",
            Self::ConvolveRows => "fs_convolve_rows",
            Self::ConvolveColumns => "fs_convolve_columns",
            Self::Upsample => "fs_upsample",
        }
    }
}

pub(crate) struct Program {
    program: ShaderProgram,
    module: naga::Module,
}

impl Program {
    pub(crate) fn parse(program: ShaderProgram) -> Result<Self, VulkanDrawError> {
        let source = match program {
            ShaderProgram::Draw => concat!(
                include_str!("shaders/draw.wgsl"),
                include_str!("shaders/coverage.wgsl"),
                include_str!("shaders/shadow.wgsl"),
                include_str!("shaders/gradient.wgsl"),
                include_str!("shaders/blend.wgsl"),
                include_str!("shaders/precise.wgsl"),
            ),
            ShaderProgram::Blur => include_str!("shaders/blur.wgsl"),
        };
        let source = format!("{source}\n{}", wgsl_prelude()?);
        let module = wgsl::parse_str(&source).map_err(|source| VulkanDrawError::ParseProgram {
            program,
            source: Box::new(source),
        })?;
        Ok(Self { program, module })
    }

    pub(crate) fn vertex_entry(&self) -> &'static str {
        match self.program {
            ShaderProgram::Draw => "vs_instance",
            ShaderProgram::Blur => "vs_cover",
        }
    }

    pub(crate) fn stage(
        &self,
        device: &Arc<Device>,
        stage: ShaderStage,
        entry_point: &'static str,
    ) -> Result<ShaderModule, VulkanDrawError> {
        let failed = |source: lavashell_vulkan::Error| VulkanDrawError::CompileProgram {
            program: self.program,
            entry_point,
            source,
        };
        let words = ValidatedShaderWords::compile(&self.module, stage, entry_point)
            .map_err(|error| failed(error.into()))?;
        ShaderModule::new(device, &words).map_err(failed)
    }
}

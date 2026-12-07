// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::{BlendRoute, Coverage, DualSourceBlending};
use crate::error::VulkanDrawError;
use crate::prelude::wgsl_prelude;
use crate::shader_composer::draw_source;
use crate::shader_groups::ShaderGroup;
use lavashell_draw::{BlendMode, ProgramId, ProgramInput};
use lavashell_enum_values::enum_with_values;
use lavashell_vulkan::{Device, ImageSamplerPair, ShaderModule, ShaderStage, ValidatedShaderWords};
use naga::front::wgsl;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderProgram {
    Draw(ShaderGroup),
    External,
    Blur,
    Encode,
    Decode,
    Copy,
    Levels,
    Registered(ProgramId),
}

pub(crate) const ENCODE_ENTRY: &str = "fs_encode";
pub(crate) const DECODE_ENTRY: &str = "fs_decode";
pub(crate) const COPY_ENTRY: &str = "fs_copy";
pub(crate) const HALVE_LEVEL_ENTRY: &str = "fs_halve_level";
pub(crate) const PLACE_LEVEL_ENTRY: &str = "fs_place_level";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum Brushing {
        Shape,
        Layer,
        Glyph,
        Image,
        GlyphImage,
    }

    pub(crate) const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum ExternalBrushing {
        Image,
        GlyphImage,
    }

    pub(crate) const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum ProgramBrushing {
        Shape,
        GlyphMask,
        Covered,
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
    pub(crate) const fn sampling(mask: bool, image: bool) -> Self {
        match (mask, image) {
            (false, false) => Self::Shape,
            (true, false) => Self::Glyph,
            (false, true) => Self::Image,
            (true, true) => Self::GlyphImage,
        }
    }

    pub(crate) const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Shape, BlendRoute::SingleSource(_)) => "fs_shape_single",
            (Self::Shape, BlendRoute::DualSource(_)) => "fs_shape_dual",
            (Self::Shape, BlendRoute::DestinationRead) => "fs_shape_read",
            (Self::Layer, BlendRoute::SingleSource(_)) => "fs_layer_single",
            (Self::Layer, BlendRoute::DualSource(_)) => "fs_layer_dual",
            (Self::Layer, BlendRoute::DestinationRead) => "fs_layer_read",
            (Self::Glyph, BlendRoute::SingleSource(_)) => "fs_glyph_single",
            (Self::Glyph, BlendRoute::DualSource(_)) => "fs_glyph_dual",
            (Self::Glyph, BlendRoute::DestinationRead) => "fs_glyph_read",
            (Self::Image, BlendRoute::SingleSource(_)) => "fs_image_single",
            (Self::Image, BlendRoute::DualSource(_)) => "fs_image_dual",
            (Self::Image, BlendRoute::DestinationRead) => "fs_image_read",
            (Self::GlyphImage, BlendRoute::SingleSource(_)) => "fs_glyph_image_single",
            (Self::GlyphImage, BlendRoute::DualSource(_)) => "fs_glyph_image_dual",
            (Self::GlyphImage, BlendRoute::DestinationRead) => "fs_glyph_image_read",
        }
    }
}

impl ExternalBrushing {
    pub(crate) const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Image, BlendRoute::SingleSource(_)) => "fs_external_image_single",
            (Self::Image, BlendRoute::DualSource(_)) => "fs_external_image_dual",
            (Self::Image, BlendRoute::DestinationRead) => "fs_external_image_read",
            (Self::GlyphImage, BlendRoute::SingleSource(_)) => "fs_external_glyph_image_single",
            (Self::GlyphImage, BlendRoute::DualSource(_)) => "fs_external_glyph_image_dual",
            (Self::GlyphImage, BlendRoute::DestinationRead) => "fs_external_glyph_image_read",
        }
    }
}

impl ProgramBrushing {
    pub(crate) const fn of_input(input: ProgramInput) -> &'static [Self] {
        match input {
            ProgramInput::Absent => &[Self::Covered],
            ProgramInput::Image => &[Self::Shape, Self::GlyphMask],
        }
    }

    pub(crate) const fn blend(self) -> BlendMode {
        match self {
            Self::Shape | Self::GlyphMask => BlendMode::Src,
            Self::Covered => BlendMode::SrcOver,
        }
    }

    const fn coverage(self) -> Coverage {
        match self {
            Self::Shape | Self::Covered => Coverage::Shared,
            Self::GlyphMask => Coverage::PerChannel,
        }
    }

    pub(crate) fn route(self, dual_source: DualSourceBlending) -> BlendRoute {
        dual_source.route(self.blend(), self.coverage())
    }

    pub(crate) const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Shape, BlendRoute::SingleSource(_)) => "fs_program_single",
            (Self::Shape, BlendRoute::DualSource(_)) => "fs_program_dual",
            (Self::Shape, BlendRoute::DestinationRead) => "fs_program_read",
            (Self::GlyphMask, BlendRoute::SingleSource(_)) => "fs_masked_program_single",
            (Self::GlyphMask, BlendRoute::DualSource(_)) => "fs_masked_program_dual",
            (Self::GlyphMask, BlendRoute::DestinationRead) => "fs_masked_program_read",
            (Self::Covered, _) => "fs_covered_program",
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
    pub(crate) fn parse_draw(group: ShaderGroup) -> Result<Self, VulkanDrawError> {
        Self::parse(ShaderProgram::Draw(group), &[&draw_source(group)])
    }

    pub(crate) fn parse_external() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::External,
            &[
                &draw_source(ShaderGroup::full()),
                include_str!("shaders/pq_transfer.wgsl"),
                include_str!("shaders/hlg_transfer.wgsl"),
                include_str!("shaders/external.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_blur() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::Blur,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/blur.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_encode() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::Encode,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/color.wgsl"),
                include_str!("shaders/rows.wgsl"),
                include_str!("shaders/encode.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_decode() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::Decode,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/color.wgsl"),
                include_str!("shaders/rows.wgsl"),
                include_str!("shaders/srgb_transfer.wgsl"),
                include_str!("shaders/pq_transfer.wgsl"),
                include_str!("shaders/decode.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_copy() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::Copy,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/copy.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_levels() -> Result<Self, VulkanDrawError> {
        Self::parse(
            ShaderProgram::Levels,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/levels.wgsl"),
            ],
        )
    }

    pub(crate) fn parse_registered(
        program: ProgramId,
        body: &str,
        input: ProgramInput,
    ) -> Result<Self, VulkanDrawError> {
        let reading = match input {
            ProgramInput::Absent => include_str!("shaders/program_coverage.wgsl"),
            ProgramInput::Image => include_str!("shaders/program_image.wgsl"),
        };
        Self::parse(
            ShaderProgram::Registered(program),
            &[
                &draw_source(ShaderGroup::full()),
                include_str!("shaders/program.wgsl"),
                reading,
                body,
            ],
        )
    }

    fn parse(program: ShaderProgram, sources: &[&str]) -> Result<Self, VulkanDrawError> {
        let source = format!("{}\n{}", sources.join("\n"), wgsl_prelude()?);
        let module = wgsl::parse_str(&source).map_err(|source| VulkanDrawError::ParseProgram {
            program,
            source: Box::new(source),
        })?;
        Ok(Self { program, module })
    }

    pub(crate) fn vertex_entry(&self) -> &'static str {
        match self.program {
            ShaderProgram::Draw(_) | ShaderProgram::External | ShaderProgram::Registered(_) => {
                "vs_instance"
            }
            ShaderProgram::Blur
            | ShaderProgram::Encode
            | ShaderProgram::Decode
            | ShaderProgram::Copy
            | ShaderProgram::Levels => "vs_cover",
        }
    }

    const fn failed(
        &self,
        entry_point: &'static str,
    ) -> impl Fn(lavashell_vulkan::Error) -> VulkanDrawError {
        VulkanDrawError::compile(self.program, entry_point)
    }

    pub(crate) fn words(
        &self,
        stage: ShaderStage,
        entry_point: &'static str,
    ) -> Result<ValidatedShaderWords, VulkanDrawError> {
        ValidatedShaderWords::compile(&self.module, stage, entry_point)
            .map_err(|error| self.failed(entry_point)(error.into()))
    }

    pub(crate) fn stage(
        &self,
        device: &Arc<Device>,
        stage: ShaderStage,
        entry_point: &'static str,
    ) -> Result<ShaderModule, VulkanDrawError> {
        let words = self.words(stage, entry_point)?;
        ShaderModule::new(device, &words).map_err(self.failed(entry_point))
    }

    fn combined_words(
        &self,
        entry_point: &'static str,
        pair: ImageSamplerPair,
    ) -> Result<ValidatedShaderWords, VulkanDrawError> {
        (self.words(ShaderStage::Fragment, entry_point)?)
            .combine_image_sampler(pair)
            .map_err(|error| self.failed(entry_point)(error.into()))
    }

    pub(crate) fn fragment_combining(
        &self,
        device: &Arc<Device>,
        entry_point: &'static str,
        pair: ImageSamplerPair,
    ) -> Result<ShaderModule, VulkanDrawError> {
        let words = self.combined_words(entry_point, pair)?;
        ShaderModule::new(device, &words).map_err(self.failed(entry_point))
    }
}

#[cfg(test)]
mod tests;

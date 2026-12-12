// SPDX-License-Identifier: GPL-3.0-only
use crate::bindings::{ShaderResource, TextureSlot};
use crate::blend_route::{BlendRoute, Coverage, DualSource};
use crate::entry_point_module::EntryPointModule;
use crate::error::DrawShaderError;
use crate::frame_tables::{FrameTable, FrameTableSlot};
use crate::image_declarations::{ImageDeclaration, image_declarations};
use crate::prelude::wgsl_prelude;
use crate::shader_composer::draw_source;
use crate::shader_groups::ShaderGroup;
use crate::target::ShaderTarget;
use lavashell_draw::{BlendMode, ProgramId, ProgramInput};
use lavashell_enum_values::enum_with_values;
use naga::Module;
use naga::front::wgsl;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderProgram {
    Draw(ShaderGroup),
    External,
    Blur(BlurOutput),
    Encode,
    Decode,
    Copy,
    Levels,
    Registered(ProgramId),
}

pub const COVER_VERTEX_ENTRY: &str = "vs_cover";
pub(crate) const VS_SHAPE_ENTRY: &str = "vs_shape";
pub(crate) const VS_GLYPH_ENTRY: &str = "vs_glyph";
pub(crate) const VS_LAYER_ENTRY: &str = "vs_layer";
pub(crate) const VS_RAMP_ENTRY: &str = "vs_ramp";
pub(crate) const VS_GLYPH_RAMP_ENTRY: &str = "vs_glyph_ramp";
pub const VS_INDEXED_ENTRY: &str = "vs_indexed";
pub const ENCODE_ENTRY: &str = "fs_encode";
pub const DECODE_ENTRY: &str = "fs_decode";
pub const FILL_ENTRY: &str = "fs_fill";
pub const COPY_ENTRY: &str = "fs_copy";
pub const HALVE_LEVEL_ENTRY: &str = "fs_halve_level";
pub const PLACE_LEVEL_ENTRY: &str = "fs_place_level";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Brushing {
        Shape,
        Layer,
        Glyph,
        Image,
        GlyphImage,
        Ramp,
        GlyphRamp,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ExternalBrushing {
        Image,
        GlyphImage,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ProgramBrushing {
        Shape,
        GlyphMask,
        Covered,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BlurOutput {
        Float16,
        Unorm8,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BlurStep {
        Downsample,
        Downsample4,
        ConvolveRows,
        ConvolveColumns,
        Convolve2d,
        Upsample,
        Upsample4,
    }

    pub const ALL;
}

impl Brushing {
    #[must_use]
    pub const fn sampling(mask: bool, image: bool) -> Self {
        match (mask, image) {
            (false, false) => Self::Shape,
            (true, false) => Self::Glyph,
            (false, true) => Self::Image,
            (true, true) => Self::GlyphImage,
        }
    }

    #[must_use]
    pub const fn vertex_entry(self) -> &'static str {
        match self {
            Self::Shape => VS_SHAPE_ENTRY,
            Self::Glyph => VS_GLYPH_ENTRY,
            Self::Layer => VS_LAYER_ENTRY,
            Self::Ramp => VS_RAMP_ENTRY,
            Self::GlyphRamp => VS_GLYPH_RAMP_ENTRY,
            Self::Image | Self::GlyphImage => VS_INDEXED_ENTRY,
        }
    }

    #[must_use]
    pub const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Shape, BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver)) => {
                "fs_shape_over"
            }
            (Self::Shape, BlendRoute::SingleSource(_)) => "fs_shape_single",
            (Self::Shape, BlendRoute::DualSource(_)) => "fs_shape_dual",
            (Self::Shape, BlendRoute::DestinationRead) => "fs_shape_read",
            (Self::Layer, BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver)) => {
                "fs_layer_over"
            }
            (Self::Layer, BlendRoute::SingleSource(_)) => "fs_layer_single",
            (Self::Layer, BlendRoute::DualSource(_)) => "fs_layer_dual",
            (Self::Layer, BlendRoute::DestinationRead) => "fs_layer_read",
            (Self::Glyph, BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver)) => {
                "fs_glyph_over"
            }
            (Self::Glyph, BlendRoute::SingleSource(_)) => "fs_glyph_single",
            (Self::Glyph, BlendRoute::DualSource(_)) => "fs_glyph_dual",
            (Self::Glyph, BlendRoute::DestinationRead) => "fs_glyph_read",
            (Self::Image, BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver)) => {
                "fs_image_over"
            }
            (Self::Image, BlendRoute::SingleSource(_)) => "fs_image_single",
            (Self::Image, BlendRoute::DualSource(_)) => "fs_image_dual",
            (Self::Image, BlendRoute::DestinationRead) => "fs_image_read",
            (
                Self::GlyphImage,
                BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver),
            ) => "fs_glyph_image_over",
            (Self::GlyphImage, BlendRoute::SingleSource(_)) => "fs_glyph_image_single",
            (Self::GlyphImage, BlendRoute::DualSource(_)) => "fs_glyph_image_dual",
            (Self::GlyphImage, BlendRoute::DestinationRead) => "fs_glyph_image_read",
            (Self::Ramp, BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver)) => {
                "fs_ramp_over"
            }
            (Self::Ramp, BlendRoute::SingleSource(_)) => "fs_ramp_single",
            (Self::Ramp, BlendRoute::DualSource(_)) => "fs_ramp_dual",
            (Self::Ramp, BlendRoute::DestinationRead) => "fs_ramp_read",
            (
                Self::GlyphRamp,
                BlendRoute::Overwrite | BlendRoute::SingleSource(BlendMode::SrcOver),
            ) => "fs_glyph_ramp_over",
            (Self::GlyphRamp, BlendRoute::SingleSource(_)) => "fs_glyph_ramp_single",
            (Self::GlyphRamp, BlendRoute::DualSource(_)) => "fs_glyph_ramp_dual",
            (Self::GlyphRamp, BlendRoute::DestinationRead) => "fs_glyph_ramp_read",
        }
    }
}

impl ExternalBrushing {
    #[must_use]
    pub const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Image, BlendRoute::Overwrite | BlendRoute::SingleSource(_)) => {
                "fs_external_image_single"
            }
            (Self::Image, BlendRoute::DualSource(_)) => "fs_external_image_dual",
            (Self::Image, BlendRoute::DestinationRead) => "fs_external_image_read",
            (Self::GlyphImage, BlendRoute::Overwrite | BlendRoute::SingleSource(_)) => {
                "fs_external_glyph_image_single"
            }
            (Self::GlyphImage, BlendRoute::DualSource(_)) => "fs_external_glyph_image_dual",
            (Self::GlyphImage, BlendRoute::DestinationRead) => "fs_external_glyph_image_read",
        }
    }
}

impl ProgramBrushing {
    #[must_use]
    pub const fn of_input(input: ProgramInput) -> &'static [Self] {
        match input {
            ProgramInput::Absent => &[Self::Covered],
            ProgramInput::Image => &[Self::Shape, Self::GlyphMask],
        }
    }

    #[must_use]
    pub const fn blend(self) -> BlendMode {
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

    #[must_use]
    pub fn route(self, dual_source: DualSource) -> BlendRoute {
        dual_source.route(self.blend(), self.coverage())
    }

    #[must_use]
    pub const fn fragment_entry(self, route: BlendRoute) -> &'static str {
        match (self, route) {
            (Self::Shape, BlendRoute::Overwrite | BlendRoute::SingleSource(_)) => {
                "fs_program_single"
            }
            (Self::Shape, BlendRoute::DualSource(_)) => "fs_program_dual",
            (Self::Shape, BlendRoute::DestinationRead) => "fs_program_read",
            (Self::GlyphMask, BlendRoute::Overwrite | BlendRoute::SingleSource(_)) => {
                "fs_masked_program_single"
            }
            (Self::GlyphMask, BlendRoute::DualSource(_)) => "fs_masked_program_dual",
            (Self::GlyphMask, BlendRoute::DestinationRead) => "fs_masked_program_read",
            (Self::Covered, _) => "fs_covered_program",
        }
    }
}

impl BlurStep {
    #[must_use]
    pub const fn fragment_entry(self) -> &'static str {
        match self {
            Self::Downsample => "fs_downsample",
            Self::Downsample4 => "fs_downsample_4",
            Self::ConvolveRows => "fs_convolve_rows",
            Self::ConvolveColumns => "fs_convolve_columns",
            Self::Convolve2d => "fs_convolve_2d",
            Self::Upsample => "fs_upsample",
            Self::Upsample4 => "fs_upsample_4",
        }
    }
}

const DRAWN_FRAME_TABLES: [FrameTableSlot; 2] = [
    FrameTableSlot {
        table: FrameTable::Words,
        resource: ShaderResource::FrameWords,
    },
    FrameTableSlot {
        table: FrameTable::InstanceOrder,
        resource: ShaderResource::InstanceOrder,
    },
];

const BLUR_FRAME_TABLES: [FrameTableSlot; 1] = [FrameTableSlot {
    table: FrameTable::Words,
    resource: ShaderResource::SourceWords,
}];

const DRAWN_IMAGES: [ImageDeclaration; 5] = [
    ImageDeclaration::texture("layer_image", ShaderResource::Texture(TextureSlot::Layer)),
    ImageDeclaration::texture(
        "destination_image",
        ShaderResource::Texture(TextureSlot::Destination),
    ),
    ImageDeclaration::texture("mask_image", ShaderResource::Texture(TextureSlot::Mask)),
    ImageDeclaration::texture("brush_image", ShaderResource::Texture(TextureSlot::Image)),
    ImageDeclaration::sampler("linear_sampler", ShaderResource::LinearSampler),
];

const EXTERNAL_IMAGES: [ImageDeclaration; 7] = [
    DRAWN_IMAGES[0],
    DRAWN_IMAGES[1],
    DRAWN_IMAGES[2],
    DRAWN_IMAGES[3],
    DRAWN_IMAGES[4],
    ImageDeclaration::texture("external_image", ShaderResource::ExternalImage),
    ImageDeclaration::sampler("external_sampler", ShaderResource::ExternalSampler),
];

const SOURCE_IMAGE: [ImageDeclaration; 1] = [ImageDeclaration::texture(
    "source_image",
    ShaderResource::SourceImage,
)];
const BLUR_IMAGES: [ImageDeclaration; 2] = [
    ImageDeclaration::texture("source_image", ShaderResource::SourceImage),
    ImageDeclaration::sampler("source_sampler", ShaderResource::SourceSampler),
];
const WORKING_IMAGE: [ImageDeclaration; 1] = [ImageDeclaration::texture(
    "working_image",
    ShaderResource::SourceImage,
)];
const OUTPUT_IMAGE: [ImageDeclaration; 1] = [ImageDeclaration::texture(
    "output_image",
    ShaderResource::SourceImage,
)];
const SOURCE_LEVEL: [ImageDeclaration; 1] = [ImageDeclaration::texture(
    "source_level",
    ShaderResource::SourceImage,
)];

impl ShaderProgram {
    const fn frame_tables(self) -> &'static [FrameTableSlot] {
        match self {
            Self::Draw(_) | Self::External | Self::Registered(_) => &DRAWN_FRAME_TABLES,
            Self::Blur(_) => &BLUR_FRAME_TABLES,
            Self::Encode | Self::Decode | Self::Copy | Self::Levels => &[],
        }
    }

    const fn images(self) -> &'static [ImageDeclaration] {
        match self {
            Self::Draw(_) | Self::Registered(_) => &DRAWN_IMAGES,
            Self::External => &EXTERNAL_IMAGES,
            Self::Blur(_) => &BLUR_IMAGES,
            Self::Copy => &SOURCE_IMAGE,
            Self::Encode => &WORKING_IMAGE,
            Self::Decode => &OUTPUT_IMAGE,
            Self::Levels => &SOURCE_LEVEL,
        }
    }
}

pub struct Program {
    id: ShaderProgram,
    target: ShaderTarget,
    module: Module,
}

impl Program {
    pub fn parse_draw(group: ShaderGroup, target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(ShaderProgram::Draw(group), target, &[&draw_source(group)])
    }

    pub fn parse_external(target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(
            ShaderProgram::External,
            target,
            &[
                &draw_source(ShaderGroup::full()),
                include_str!("shaders/pq_transfer.wgsl"),
                include_str!("shaders/hlg_transfer.wgsl"),
                include_str!("shaders/external.wgsl"),
            ],
        )
    }

    pub fn parse_blur(output: BlurOutput, target: ShaderTarget) -> Result<Self, DrawShaderError> {
        let finish = match output {
            BlurOutput::Float16 => include_str!("shaders/blur_finish_f16.wgsl"),
            BlurOutput::Unorm8 => include_str!("shaders/blur_finish_unorm8.wgsl"),
        };
        Self::parse(
            ShaderProgram::Blur(output),
            target,
            &[
                include_str!("shaders/cover.wgsl"),
                finish,
                include_str!("shaders/blur.wgsl"),
            ],
        )
    }

    pub fn parse_encode(target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(
            ShaderProgram::Encode,
            target,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/color.wgsl"),
                include_str!("shaders/rows.wgsl"),
                include_str!("shaders/pq_transfer.wgsl"),
                include_str!("shaders/encode.wgsl"),
            ],
        )
    }

    pub fn parse_decode(target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(
            ShaderProgram::Decode,
            target,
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

    pub fn parse_copy(target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(
            ShaderProgram::Copy,
            target,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/copy.wgsl"),
            ],
        )
    }

    pub fn parse_levels(target: ShaderTarget) -> Result<Self, DrawShaderError> {
        Self::parse(
            ShaderProgram::Levels,
            target,
            &[
                include_str!("shaders/cover.wgsl"),
                include_str!("shaders/levels.wgsl"),
            ],
        )
    }

    pub fn parse_registered(
        program: ProgramId,
        body: &str,
        input: ProgramInput,
        target: ShaderTarget,
    ) -> Result<Self, DrawShaderError> {
        let reading = match input {
            ProgramInput::Absent => include_str!("shaders/program_coverage.wgsl"),
            ProgramInput::Image => include_str!("shaders/program_image.wgsl"),
        };
        Self::parse(
            ShaderProgram::Registered(program),
            target,
            &[
                &draw_source(ShaderGroup::full()),
                include_str!("shaders/program.wgsl"),
                reading,
                body,
            ],
        )
    }

    fn parse(
        program: ShaderProgram,
        target: ShaderTarget,
        sources: &[&str],
    ) -> Result<Self, DrawShaderError> {
        let source = format!(
            "{}\n{}\n{}\n{}",
            sources.join("\n"),
            target.frame_storage.declarations(program.frame_tables()),
            image_declarations(program.images()),
            wgsl_prelude(target)?
        );
        let mut module =
            wgsl::parse_str(&source).map_err(|source| DrawShaderError::ParseProgram {
                program,
                source: Box::new(source),
            })?;
        target.adapt_module(&mut module);
        Ok(Self {
            id: program,
            target,
            module,
        })
    }

    #[must_use]
    pub const fn id(&self) -> ShaderProgram {
        self.id
    }

    #[must_use]
    pub const fn module(&self) -> &Module {
        &self.module
    }

    pub fn entry_point(&self, entry_point: &str) -> Result<EntryPointModule, DrawShaderError> {
        EntryPointModule::compile(self.id, self.target, &self.module, entry_point)
    }
}

#[cfg(test)]
mod tests;

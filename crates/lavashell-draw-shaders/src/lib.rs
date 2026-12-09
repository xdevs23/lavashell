// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod records;
pub mod shader_codes;
pub mod tiles;

mod blend_route;
mod entry_point_module;
mod error;
mod frame_tables;
mod prelude;
mod programs;
mod shader_composer;
mod shader_groups;
mod target;

pub use blend_route::{AddedBlend, BlendFactor, BlendRoute, Coverage, DualSource, FixedBlend};
pub use entry_point_module::{EntryPointModule, GlslEsSource};
pub use error::DrawShaderError;
pub use frame_tables::{FrameStorage, TEXEL_TABLE_WORDS_PER_TEXEL};
pub use programs::{
    BlurStep, Brushing, COPY_ENTRY, DECODE_ENTRY, ENCODE_ENTRY, ExternalBrushing,
    HALVE_LEVEL_ENTRY, PLACE_LEVEL_ENTRY, Program, ProgramBrushing, ShaderProgram,
};
pub use shader_composer::draw_source;
pub use shader_groups::{
    MenuGroup, MenuGroups, Partition, ShaderFeature, ShaderFeatures, ShaderGroup,
};
pub use target::{ClipY, ConstantsBinding, ShaderTarget};

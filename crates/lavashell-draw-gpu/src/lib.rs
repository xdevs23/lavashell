// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod cost_table;
mod error;
mod frame_inputs;
mod glyph_pages;
mod held_images;
mod instance_space;
mod packing;
mod pixel_ranges;
mod staged_bytes;
mod steps;
mod uploaded_images;
mod valid_pixels;
mod word_space;
mod workload;

pub use cost_table::CostTable;
pub use error::{CountedValue, GpuDrawError};
pub use frame_inputs::{
    BoundExternalImages, ExternalSamplingKey, ProgramSupport, RootInputs, SampledExternal,
    TexelExtent,
};
pub use glyph_pages::{AtlasPage, GlyphPages, MaskUpload};
pub use held_images::HeldImages;
pub use instance_space::InstanceSpace;
pub use packing::{
    FrameData, FrameShading, PathTileCache, PieceRouting, SurfacePacking, TimedSpan,
};
pub use pixel_ranges::{covering, covers_no_pixels};
pub use staged_bytes::{MaskStaging, SpaceWrite, StagedBytes, TexelStaging};
pub use steps::{
    BlurJob, DrawRun, FadeBelow, GeometryRun, ImageTexture, PassClear, PassStart, ProgramSight,
    RootStart, Shading, SightBlur, Step,
};
pub use uploaded_images::{
    FrameImages, ImageKey, ImageLevels, ImageUse, LevelPlace, UploadedImages,
};
pub use valid_pixels::{CopiedStart, ValidPixels};
pub use word_space::narrow_to_f32;
pub use workload::{DrawnShading, WorkloadTracker};

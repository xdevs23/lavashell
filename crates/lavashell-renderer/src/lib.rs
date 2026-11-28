// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod color;
mod compositing;
mod damage;
mod destination;
#[cfg(any(test, feature = "test-support"))]
pub mod effect_checks;
pub mod effect_registry;
mod effects;
mod error;
mod failure;
mod field;
mod fonts;
mod gpu_timing;
mod image;
mod input_region;
mod packet_cache;
pub mod paint;
mod plan;
mod raster;
mod renderer_implementations;
mod repeated_leaves;
mod resources;
mod retention;
mod scalar;
mod scene_image;
mod silhouette;
pub mod source_filters;
mod stream;
pub mod text;
mod text_alignment;
mod text_cache;

pub use compositing::BlendSpace;
pub use damage::DamageMode;
pub use error::{Error, FailureList, MultipleFailures, SkslDiagnostic};
pub use failure::DrawFailure;
pub use field::{FieldRoom, UniformRange};
pub use fonts::{FontOrigin, Fonts, RegisteredFont};
pub use gpu_timing::{Collected, FrameTiming, GpuSample, GpuSampleTimer, SampleKind, SampleTag};
pub use image::{Pixels, decode_image, encoded_image, png_export_info, raster_png};
pub use input_region::{InputSizeError, input_cells};
pub use lavashell_draw_fonts::SystemFonts;
pub use packet_cache::PacketCaching;
pub use paint::{
    OutlineError, Painter, StreamFrames, StreamImportHandle, StreamPixels, StreamRejection,
    SurfaceFrame, UnsampledFormat, outline_path, skpoint, skrect,
};
pub use raster::RasterMode;
pub use renderer_implementations::{
    RendererFailure, RendererImplementation, RendererTarget, SharedRendererImplementation,
    add_renderer, select_renderer,
};
pub use scalar::{scalar, scalars};
pub use scene_image::{SceneImage, SceneImageLease};
pub use skia_safe as skia;
pub use stream::{
    BufferQueue, CompletionStatus, Completions, FrameDevice, FrameImporter, FrameSampler,
    FrameSource, ImportHandBack, Latch, LatchAccess, LatchedFrames, ProducedFrame, Sampling,
    Stream, StreamBackend, Taken,
};

#[cfg(test)]
mod compositing_tests;
#[cfg(test)]
mod effects_tests;
#[cfg(test)]
mod float_asserts;
#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod packet_cache_tests;
#[cfg(test)]
mod repeated_leaves_tests;
#[cfg(test)]
mod retained_tests;
#[cfg(test)]
mod scaled_frame_tests;
#[cfg(any(test, feature = "test-support"))]
pub use field::test_shapes;
#[cfg(any(test, feature = "test-support"))]
pub mod test_damage;
#[cfg(any(test, feature = "test-support"))]
pub mod test_error;
#[cfg(any(test, feature = "test-support"))]
pub mod test_font;
#[cfg(any(test, feature = "test-support"))]
pub mod test_images;
#[cfg(any(test, feature = "test-support"))]
pub mod test_readings;
#[cfg(any(test, feature = "test-support"))]
pub mod test_scenes;
#[cfg(any(test, feature = "test-support"))]
pub mod test_surfaces;
#[cfg(test)]
mod test_variants;

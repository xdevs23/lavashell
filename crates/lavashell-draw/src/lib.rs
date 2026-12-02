// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod backend;
mod blend;
mod blur;
mod clip;
mod color;
mod coverage;
mod error;
mod external_color;
mod external_pixels;
mod field;
mod frame_cache;
mod frames_in_flight;
mod geometry;
mod glyph;
mod gradient;
mod image;
mod image_brush;
mod paint;
mod path;
mod path_area;
mod placement;
mod planner;
mod primitive;
mod program;
mod scalar;
mod scene;
mod shadow;
mod shape;
mod stroke;
mod target;
mod timing;

#[cfg(test)]
mod tests;

pub use backend::{
    BackendFactory, BackendLayer, CanvasBackend, CompletedFrame, FrameCpuTime, FrameMetrics,
    ReadbackPixels, ReadbackRequest, SelectedBackend, SubmissionTimes, SurfaceBackend,
    register_backend, select_backend,
};
pub use blend::BlendMode;
pub use blur::{BlurEdgeMode, BlurPyramidPlan, BlurredRegion, blur_region};
pub use bytemuck::{Pod, Zeroable};
pub use clip::{Clip, ClipShape, ClipSide};
pub use color::{
    ACHROMATIC_CHROMA, ColorPrimaries, GamutMatrix, HDR_REFERENCE_WHITE_NITS, HuePath,
    InterpolationSpace, LINEAR_SRGB_FROM_OKLAB_LMS, LinearRec2020, OKLAB_FROM_LMS_ROOTS,
    OKLAB_LMS_FROM_LINEAR_SRGB, OKLAB_LMS_ROOTS_FROM_OKLAB, OklchColor, OutputColorSpace,
    OutputEncoding, OutputFormat, PQ_C1, PQ_C2, PQ_C3, PQ_M1, PQ_M2, PQ_PEAK_IN_WORKING_UNITS,
    PixelBuffer, PixelStorage, REC2020_LUMA, Rgb10A2Pixel, SCRGB_WORKING_SCALE, TransferFunction,
    UNPREMULTIPLIED_ALPHA_FLOOR, WorkingColor, WorkingPixel, nearest_output_code,
    ordered_dither_offsets,
};
pub use coverage::{
    BranchSide, ConvexOutline, CoverageRow, EdgeLine, EllipseBranch, OutlineEdge, OutlinePiece,
    PixelCoverage,
};
pub use error::DrawError;
pub use external_color::{ExternalAlpha, ExternalColor, SampledTransfer};
pub use external_pixels::ExternalPixels;
pub use field::{ContourField, ExactField, FieldMember, RoundedBox, UnionField, union_blend_width};
pub use frame_cache::FrameCache;
pub use frames_in_flight::FramesInFlight;
pub use geometry::{
    AffineTransform, CornerRadii, CornerRadius, EllipseRadii, LARGEST_FRAMEBUFFER_PX,
    NormalizedCornerRadii, PixelExtent, PixelRange, PixelRect, RoundedRect, VectorPoint,
    pixel_at_or_below,
};
pub use glyph::{
    AtlasFormat, AtlasPlacement, AtlasSlot, GlyphAtlas, GlyphAtlasFull, GlyphAtlasHost,
    GlyphDrawing, GlyphFaceId, GlyphMask, GlyphMaskKey, GlyphMaskKind, GlyphMaskPixels, GlyphMasks,
    GlyphPositioning, GlyphRun, GlyphsShape, PositionedGlyph, RunGlyph, SubpixelOrigin,
};
pub use gradient::{
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, SweepDirection,
};
pub use image::WorkingImage;
pub use image_brush::{
    ExternalImageId, ImageBrush, ImageFilter, ImageHandle, ImageId, ImageSampling, ImageSource,
    mip_level_of_detail,
};
pub use lavashell_thread_cpu_clock::{ThreadCpuClockError, ThreadCpuStamp};
pub use paint::{Brush, Paint};
pub use path::{
    FLATTENING_TOLERANCE_PX, FillRule, FlatSegment, PathCommand, PathContour, PathData,
};
pub use path_area::{FlattenedPath, PathArea, cells_inside_areas};
pub use placement::Placement;
pub use planner::{
    BackdropBlurPass, CompositePass, EnclosingGroup, ExecutionPlan, FramePlanner, GeometryPass,
    OpenedGroup, PassKind, PlannedBatch, PlannedLeaf, PlannerMetrics, TargetStart, WorkingTargetId,
};
pub use primitive::{LoweringScope, PathCache, PrimitiveOp, PrimitivePaint, PrimitiveShape};
pub use program::{
    BoundProgram, CoverageBody, CoverageSite, DestinationBlur, DeviceProgramRead,
    ErasedProgramCall, InputReadingBody, LayerProgramCall, PlacedProgramCall, Program,
    ProgramBodies, ProgramCall, ProgramError, ProgramId, ProgramInput, ProgramLayer,
    ProgramPlacement, ProgramRead, ProgramReads, ProgramRegisteredTwice, ProgramSite,
    ReadsCoverage, ReadsDestination, ReadsLayer, ReadsRegion, ReferenceBody, RegionProgramCall,
    RegisteredProgram, draw_error_from_program, program_error_from_draw, register_program,
};
pub use scalar::{
    FiniteScalar, NonNegativeScalar, PositiveScalar, ScalarError, UnitInterval, narrow_f64_to_f32,
    whole_number_at_or_below,
};
pub use scene::{
    BackdropBlur, CommandKind, DrawnArea, FrameDraft, FrameSceneRef, FrameSession, Group,
    GroupLayer, LeafDraft, LeafId, PrimitiveCommand, RetainedLeaf, SceneCommands, SceneItem,
    SceneItems, SceneScope,
};
pub use shadow::{RoundedShadow, SHADOW_REACH_SIGMAS, ShadowInterior, ShadowParameters};
pub use shape::{
    ClipOutline, ClipStack, DeviceCorner, OutlineClip, PathShape, RoundedRectShape, ShapeArena,
    ShapeId,
};
pub use stroke::{Stroke, StrokeCap, StrokeJoin};
pub use target::HostTarget;
pub use timing::{FrameId, FrameTimings, PassTiming, PassTimings, TimingLabel, UntimedPasses};

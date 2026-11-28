// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod backend;
mod blend;
mod blur;
mod color;
mod coverage;
mod error;
mod geometry;
mod gradient;
mod image;
mod paint;
mod path;
mod planner;
mod primitive;
mod scalar;
mod scene;
mod shadow;
mod shape;
mod target;

#[cfg(test)]
mod tests;

pub use backend::{
    BackendFactory, BackendLayer, CanvasBackend, CompletedFrame, FrameMetrics, ReadbackPixels,
    ReadbackRequest, SelectedBackend, SubmissionTimes, register_backend, select_backend,
};
pub use blend::BlendMode;
pub use blur::{BlurEdgeMode, BlurPyramidPlan, BlurredRegion, blur_region};
pub use color::{
    ACHROMATIC_CHROMA, ColorPrimaries, GamutMatrix, HDR_REFERENCE_WHITE_NITS, HuePath,
    InterpolationSpace, LINEAR_SRGB_FROM_OKLAB_LMS, LinearRec2020, OKLAB_FROM_LMS_ROOTS,
    OKLAB_LMS_FROM_LINEAR_SRGB, OKLAB_LMS_ROOTS_FROM_OKLAB, OklchColor, OutputColorSpace,
    OutputEncoding, OutputFormat, PixelBuffer, PixelStorage, REC2020_LUMA, Rgb10A2Pixel,
    SCRGB_WORKING_SCALE, TransferFunction, UNPREMULTIPLIED_ALPHA_FLOOR, WorkingColor, WorkingPixel,
};
pub use coverage::{
    BranchSide, ConvexOutline, CoverageRow, EdgeLine, EllipseBranch, OutlineEdge, OutlinePiece,
    PixelCoverage,
};
pub use error::DrawError;
pub use geometry::{
    AffineTransform, CornerRadii, CornerRadius, EllipseRadii, LARGEST_FRAMEBUFFER_PX,
    NormalizedCornerRadii, PixelExtent, PixelRange, PixelRect, RoundedRect, VectorPoint,
};
pub use gradient::{
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, SweepDirection,
};
pub use image::WorkingImage;
pub use paint::{Brush, Paint};
pub use path::{
    FLATTENING_TOLERANCE_PX, FillRule, FlatSegment, PathCommand, PathContour, PathData,
};
pub use planner::{
    BackdropBlurPass, CompositePass, ExecutionPlan, FramePlanner, GeometryPass, PassKind,
    PlannedBatch, PlannedLeaf, PlannerMetrics, WorkingTargetId,
};
pub use primitive::{LoweringScope, PathCache, PrimitiveOp, PrimitiveShape};
pub use scalar::{
    FiniteScalar, NonNegativeScalar, PositiveScalar, UnitInterval, narrow_f64_to_f32,
};
pub use scene::{
    BackdropBlur, CommandKind, DrawnArea, FrameDraft, FrameSceneRef, FrameSession, Group,
    LeafDraft, LeafId, PrimitiveCommand, RetainedLeaf, SceneCommands, SceneItem, SceneItems,
    SceneScope,
};
pub use shadow::{RoundedShadow, SHADOW_REACH_SIGMAS, ShadowInterior, ShadowParameters};
pub use shape::{ClipStack, DeviceCorner, PathShape, RoundedRectShape, ShapeArena, ShapeId};
pub use target::HostTarget;

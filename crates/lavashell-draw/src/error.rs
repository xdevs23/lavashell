// SPDX-License-Identifier: GPL-3.0-only
use crate::color::OutputFormat;
use crate::geometry::PixelExtent;
use crate::scene::CommandKind;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};

#[derive(Debug, thiserror::Error)]
pub enum DrawError {
    #[error("value {0} is not finite")]
    NotFinite(f64),
    #[error("value {0} must be non-negative and finite")]
    NotNonNegative(f64),
    #[error("value {0} must be strictly positive and finite")]
    NotPositive(f64),
    #[error("value {0} must lie in [0.0, 1.0]")]
    OutsideUnitInterval(f64),
    #[error("rectangle coordinates are inverted: [{min_x}, {max_x}] x [{min_y}, {max_y}]")]
    InvertedRect {
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
    },
    #[error("pixel extent must have non-zero width and height, got {width}x{height}")]
    EmptyExtent { width: u32, height: u32 },
    #[error(
        "the extent {width}x{height} is larger than the largest framebuffer of {largest} pixels"
    )]
    ExtentTooLarge {
        width: u32,
        height: u32,
        largest: u32,
    },
    #[error("transform matrix {0:?} does not have a finite inverse")]
    SingularTransform([f64; 6]),
    #[error("composing the transforms gives values outside the finite range")]
    TransformOverflow,
    #[error("the transformed geometry leaves the finite range")]
    GeometryOverflow,
    #[error("the colour channel {value} lies outside the range a working target holds")]
    OutsideWorkingRange { value: f64 },
    #[error("gradient stop positions must be non-decreasing")]
    UnsortedGradientStops,
    #[error("a linear gradient needs start and end points a normal distance apart")]
    CoincidentLinearGradientEnds,
    #[error("a two-point conical gradient needs two distinct circles")]
    IdenticalConicalGradientCircles,
    #[error("a curve needs {steps} line segments, more than the {largest} a curve may have")]
    PathTooDetailed { steps: f64, largest: f64 },
    #[error("a blur of sigma {sigma} needs a kernel wider than a target can hold")]
    BlurTooWide { sigma: f64 },
    #[error("value {value} overflows f32")]
    ScalarNarrowingOverflow { value: f64 },
    #[error("value {value} overflows a 16-bit float")]
    HalfFloatOverflow { value: f64 },
    #[error("the pixel buffer contains {actual} pixels, but the extent needs {expected}")]
    PixelBufferLength { expected: usize, actual: usize },
    #[error("the pixel ({x}, {y}) lies outside the buffer of extent {extent}")]
    PixelOutsideBuffer { x: u32, y: u32, extent: PixelExtent },
    #[error("the buffer holds {stored:?} pixels, not the {requested:?} pixels asked for")]
    WrongPixelFormat {
        requested: OutputFormat,
        stored: OutputFormat,
    },
    #[error("the plan has the extent {plan}, but the target has the extent {target}")]
    TargetExtentMismatch {
        plan: PixelExtent,
        target: PixelExtent,
    },
    #[error("the recorded {command:?} command cannot be drawn")]
    Lowering {
        command: CommandKind,
        #[source]
        source: Box<DrawError>,
    },
    #[error("the {backend} backend failed")]
    BackendFailed {
        backend: &'static str,
        #[source]
        failure: ErasedFailure,
    },
}

impl DrawError {
    pub(crate) fn lowering(command: CommandKind) -> impl FnOnce(Self) -> Self {
        move |source| Self::Lowering {
            command,
            source: Box::new(source),
        }
    }
}

impl NamesNextStep for DrawError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::BackendFailed { failure, .. } => failure.next_step(),
            Self::Lowering { source, .. } => source.next_step(),
            Self::TargetExtentMismatch { .. }
            | Self::PixelBufferLength { .. }
            | Self::PixelOutsideBuffer { .. }
            | Self::WrongPixelFormat { .. } => NextStep::ReportTheFailure,
            Self::NotFinite(_)
            | Self::NotNonNegative(_)
            | Self::NotPositive(_)
            | Self::OutsideUnitInterval(_)
            | Self::InvertedRect { .. }
            | Self::EmptyExtent { .. }
            | Self::ExtentTooLarge { .. }
            | Self::SingularTransform(_)
            | Self::TransformOverflow
            | Self::GeometryOverflow
            | Self::OutsideWorkingRange { .. }
            | Self::UnsortedGradientStops
            | Self::CoincidentLinearGradientEnds
            | Self::IdenticalConicalGradientCircles
            | Self::PathTooDetailed { .. }
            | Self::BlurTooWide { .. }
            | Self::ScalarNarrowingOverflow { .. }
            | Self::HalfFloatOverflow { .. } => NextStep::ChangeTheScene,
        }
    }
}

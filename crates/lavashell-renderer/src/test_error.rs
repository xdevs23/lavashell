// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    BackdropCellsError, DrawFailure, Error, FontRegistrationError, FramePlanError, InputCellsError,
    OutlineError,
};
use lavashell_core::animation::{AnimationError, KeyframesError, MotionError, SpringError};
use lavashell_core::prelude::{NumberError, PixelImageError};
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::tree::ApplyError;
use lavashell_core::shape::PointsError;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::FrameFailure;
use log::SetLoggerError;
use std::array::TryFromSliceError;
use std::convert::Infallible;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum TestError {
    #[error(transparent)]
    Renderer(#[from] Error),
    #[error(transparent)]
    FontRegistration(#[from] FontRegistrationError),
    #[error(transparent)]
    FramePlan(#[from] FramePlanError<Infallible>),
    #[error(transparent)]
    DrawFailure(#[from] DrawFailure),
    #[error(transparent)]
    Scene(#[from] ApplyError),
    #[error(transparent)]
    Packet(#[from] UnbalancedRestore),
    #[error(transparent)]
    Failed(#[from] FrameFailure),
    #[error(transparent)]
    Points(#[from] PointsError),
    #[error(transparent)]
    Drawing(#[from] lavashell_draw::DrawError),
    #[error(transparent)]
    Scalar(#[from] lavashell_draw::ScalarError),
    #[error(transparent)]
    Programs(#[from] lavashell_draw::ProgramRegisteredTwice),
    #[error(transparent)]
    ImageFile(#[from] lavashell_draw_image::ImageFileError),
    #[error(transparent)]
    InputCells(#[from] InputCellsError),
    #[error(transparent)]
    BackdropCells(#[from] BackdropCellsError),
    #[error(transparent)]
    Outline(#[from] OutlineError),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error(transparent)]
    PixelImage(#[from] PixelImageError),
    #[error(transparent)]
    Animation(#[from] AnimationError),
    #[error(transparent)]
    Keyframes(#[from] KeyframesError),
    #[error(transparent)]
    Motion(#[from] MotionError),
    #[error(transparent)]
    Spring(#[from] SpringError),
    #[error(transparent)]
    Ids(#[from] IdsExhausted),
    #[error(transparent)]
    PrivateText(#[from] lavashell_test_fixtures::PrivateTextEncodingError),
    #[error("a number does not fit its integer type")]
    Integer(#[from] TryFromIntError),
    #[error("a texel does not have the bytes of a float")]
    Texel(#[from] TryFromSliceError),
    #[error("the scale {0} is no density")]
    NoDensity(f64),
    #[error("a union needs at least one member")]
    NoMembers,
    #[error("pixel buffers of {counts:?} pixels in rows of {widths:?} cannot be paired")]
    UnpairedPixels {
        widths: [usize; 2],
        counts: [usize; 2],
    },
    #[error("the result has no {0}")]
    Missing(&'static str),
    #[error("the result is not {0}")]
    Unexpected(&'static str),
    #[error("{0} is not set")]
    UnsetVariable(&'static str),
    #[error("the test process has a logger that is not the recorder of the test")]
    Logger(#[source] &'static SetLoggerError),
}

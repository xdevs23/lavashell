// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, ThemeChoice};
use lavashell::prelude::{ComponentFailure, FontRegistrationError};
use lavashell_core::view::FrameError;
use lavashell_renderer::Error as RendererError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestError {
    #[error(transparent)]
    Example(#[from] Error),
    #[error("cannot load the example fonts")]
    Fonts(#[from] FontRegistrationError),
    #[error("cannot create the shaper that measures the text of a view")]
    Shaper(#[from] RendererError),
    #[error("cannot show the frame of the view")]
    Frame(#[from] FrameError),
    #[error("a component of the view failed in a frame")]
    ComponentsFailed(Vec<ComponentFailure>),
    #[error("the view has no control for the theme choice {0:?}")]
    MissingControl(ThemeChoice),
}

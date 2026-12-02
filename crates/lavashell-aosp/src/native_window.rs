// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use crate::display_frame_requests::DisplayFrameRequest;
use crate::platform::ndk;
use lavashell_core::prelude::{FrameTime, PixelSize};
use lavashell_platform::{PresentFrame, SurfaceControl};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presentation {
    AtOnce,
    AtFrameTime,
}

impl Presentation {
    fn time(self, frame: &FrameTime) -> Option<Duration> {
        match self {
            Self::AtOnce => None,
            Self::AtFrameTime => Some(frame.presentation),
        }
    }
}

#[derive(Clone)]
pub struct NativeWindow {
    pub(crate) window: ndk::native_window::NativeWindow,
    presentation: Presentation,
    display_frame: Option<DisplayFrameRequest>,
}

impl NativeWindow {
    #[must_use]
    pub fn new(window: ndk::native_window::NativeWindow) -> Self {
        Self {
            window,
            presentation: Presentation::AtOnce,
            display_frame: None,
        }
    }

    pub(crate) fn presenting(
        &self,
        presentation: Presentation,
        display_frame: Option<DisplayFrameRequest>,
    ) -> Self {
        Self {
            window: self.window.clone(),
            presentation,
            display_frame,
        }
    }

    pub(crate) fn size(&self) -> Result<PixelSize, Error> {
        let (width, height) = (self.window.width(), self.window.height());
        match (u32::try_from(width), u32::try_from(height)) {
            (Ok(width), Ok(height)) => Ok(PixelSize::new(width, height)),
            _ => Err(Error::WindowSize { width, height }),
        }
    }
}

impl SurfaceControl for NativeWindow {
    type Error = Infallible;
    type Message = Infallible;

    fn receive(&mut self, message: Infallible) {
        match message {}
    }

    fn presentation_time(&self, frame: &FrameTime) -> Option<Duration> {
        self.presentation.time(frame)
    }

    fn before_present(&mut self, _frame: &PresentFrame) {
        if let Some(display_frame) = &self.display_frame {
            display_frame.request();
        }
    }
}

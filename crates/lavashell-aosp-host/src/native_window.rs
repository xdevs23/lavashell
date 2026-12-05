// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::DisplayFrameRequest;
use crate::native_api::NativeApi;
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

#[derive(Debug, thiserror::Error)]
#[error("the native window reports {width} × {height} pixels, which is a failure status of AOSP")]
pub struct WindowSizeStatus {
    width: i32,
    height: i32,
}

pub struct NativeWindow<P: NativeApi> {
    pub(crate) window: P::Window,
    presentation: Presentation,
    display_frame: Option<DisplayFrameRequest>,
}

impl<P: NativeApi> Clone for NativeWindow<P> {
    fn clone(&self) -> Self {
        self.presenting(self.presentation, self.display_frame.clone())
    }
}

impl<P: NativeApi> NativeWindow<P> {
    #[must_use]
    pub fn new(window: P::Window) -> Self {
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

    pub(crate) fn size(&self) -> Result<PixelSize, WindowSizeStatus> {
        let (width, height) = P::window_lengths(&self.window);
        match (u32::try_from(width), u32::try_from(height)) {
            (Ok(width), Ok(height)) => Ok(PixelSize::new(width, height)),
            _ => Err(WindowSizeStatus { width, height }),
        }
    }
}

impl<P: NativeApi> SurfaceControl for NativeWindow<P> {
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

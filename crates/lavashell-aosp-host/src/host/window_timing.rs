// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::DisplayFrameRequests;
use crate::native_api::NativeApi;
use crate::native_window::{NativeWindow, Presentation};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::OutputId;

pub(crate) struct WindowTiming {
    pub(crate) presentation: Presentation,
    pub(crate) display_frames: Option<DisplayFrameRequests>,
}

pub(crate) struct ScreenTiming {
    presentation: Presentation,
    display_frames: Option<DisplayFrameRequests>,
}

impl WindowTiming {
    pub(super) fn of_screen(&self, output: OutputId, main: OutputId) -> ScreenTiming {
        ScreenTiming {
            presentation: self.presentation,
            display_frames: (self.display_frames.clone()).filter(|_| output == main),
        }
    }
}

impl ScreenTiming {
    pub(super) fn control<P: NativeApi>(
        &self,
        window: &NativeWindow<P>,
        surface: SurfaceId,
    ) -> NativeWindow<P> {
        let display_frame =
            (self.display_frames.as_ref()).map(|requests| requests.for_surface(surface));
        window.presenting(self.presentation, display_frame)
    }
}

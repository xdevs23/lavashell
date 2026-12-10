// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::DisplayFrameRequests;
use crate::native_api::NativeApi;
use crate::native_window::{NativeWindow, Presentation, PresentationReporting};
use lavashell_actor::Outlet;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{OutputId, TimingEvent};

pub(crate) struct WindowTiming {
    pub(crate) presentation: Presentation,
    pub(crate) reports_presentation: bool,
    pub(crate) display_frames: Option<DisplayFrameRequests>,
}

pub(crate) struct ScreenTiming {
    presentation: Presentation,
    reports_presentation: bool,
    display_frames: Option<DisplayFrameRequests>,
}

impl WindowTiming {
    pub(super) fn of_screen(&self, output: OutputId, main: OutputId) -> ScreenTiming {
        ScreenTiming {
            presentation: self.presentation,
            reports_presentation: self.reports_presentation,
            display_frames: (self.display_frames.clone()).filter(|_| output == main),
        }
    }
}

impl ScreenTiming {
    pub(super) fn control<P: NativeApi>(
        &self,
        window: &NativeWindow<P>,
        surface: SurfaceId,
        scheduler: &Outlet<TimingEvent>,
    ) -> NativeWindow<P> {
        let display_frame =
            (self.display_frames.as_ref()).map(|requests| requests.for_surface(surface));
        let presentation_reporting = self
            .reports_presentation
            .then(|| PresentationReporting::new(surface, scheduler.clone()));
        window.presenting(self.presentation, display_frame, presentation_reporting)
    }
}

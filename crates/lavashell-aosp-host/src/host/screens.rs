// SPDX-License-Identifier: GPL-3.0-only
use super::added_screens::AddedScreens;
use super::served_screen::{ReleasedSurface, ServedScreen};
use super::window_timing::WindowTiming;
use super::{AospError, AospReports};
use crate::input::screen_of_mouse;
use crate::native_api::NativeApi;
use crate::pointer_icon::SystemPointerIcon;
use lavashell_core::frame::FrameDemand;
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::Cursor;
use lavashell_platform::{
    AccessibilityRequest, CreateRefusal, DisplayFrameTiming, OutputId, PlatformEvent,
    PointerDevice, SurfaceRequest, SurfaceSpec, TextInputRequest,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;

#[derive(Clone, Copy)]
pub(super) enum Created {
    On(OutputId),
    Refused,
}

enum Addressed<'a, P: NativeApi> {
    Open(&'a mut ServedScreen<P>),
    Refused,
}

pub(crate) struct Screens<P: NativeApi> {
    served: BTreeMap<OutputId, ServedScreen<P>>,
    surfaces: BTreeMap<SurfaceId, Created>,
    added: AddedScreens,
    timing: WindowTiming,
}

impl<P: NativeApi> Screens<P> {
    pub(super) fn new(timing: WindowTiming, added: AddedScreens) -> Self {
        Self {
            served: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            added,
            timing,
        }
    }

    pub(crate) fn admit_added(&mut self, reports: &AospReports<P>) {
        let main = self.added.main();
        for (output, display) in self.added.take() {
            let timing = self.timing.of_screen(output, main);
            let screen = ServedScreen::added(output, display, timing, reports);
            let _output_ids_are_issued_once = self.served.insert(output, screen);
        }
    }

    pub(crate) fn on_output(
        &mut self,
        output: OutputId,
    ) -> Result<&mut ServedScreen<P>, AospError> {
        self.find_present(output).ok_or(AospError::NoScreen(output))
    }

    pub(super) fn remove(
        &mut self,
        output: OutputId,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        self.on_output(output)?.remove(reports);
        self.forget_if_gone(output);
        Ok(())
    }

    pub(super) fn execute(
        &mut self,
        request: SurfaceRequest,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        match request {
            SurfaceRequest::Create { surface, spec } => self.create(surface, spec, reports)?,
            SurfaceRequest::Destroy(surface) => match self.find_addressed(surface)? {
                Addressed::Open(screen) => screen.destroy(reports),
                Addressed::Refused => {
                    let _refused_once = self.surfaces.remove(&surface);
                }
            },
            SurfaceRequest::DetachWindow(surface) => {
                if let Addressed::Open(screen) = self.find_addressed(surface)? {
                    screen.detach_window(reports);
                }
            }
            SurfaceRequest::Release(surface) => {
                if let Addressed::Open(screen) = self.find_addressed(surface)?
                    && let ReleasedSurface::Ended = screen.release()
                {
                    let output = screen.output();
                    let _released_once = self.surfaces.remove(&surface);
                    self.forget_if_gone(output);
                }
            }
        }
        Ok(())
    }

    pub(super) fn report_frame_demand(
        &mut self,
        surface: SurfaceId,
        demand: FrameDemand,
    ) -> Result<(), AospError> {
        if let Addressed::Open(screen) = self.find_addressed(surface)? {
            screen.report_frame_demand(demand);
        }
        Ok(())
    }

    pub(super) fn change_text_session(
        &mut self,
        request: TextInputRequest,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        let TextInputRequest { surface, session } = request;
        if let Addressed::Open(screen) = self.find_addressed(surface)? {
            screen.change_text_session(surface, session, reports);
        }
        Ok(())
    }

    pub(super) fn screen_of(
        &mut self,
        surface: SurfaceId,
    ) -> Result<Option<&ServedScreen<P>>, AospError> {
        Ok(match self.find_addressed(surface)? {
            Addressed::Open(screen) => Some(screen),
            Addressed::Refused => None,
        })
    }

    pub(super) fn change_accessibility(
        &mut self,
        request: AccessibilityRequest,
    ) -> Result<(), AospError> {
        let surface = match &request {
            AccessibilityRequest::Publish { surface, .. }
            | AccessibilityRequest::SetWindowFocus { surface, .. } => *surface,
        };
        match self.find_addressed(surface)? {
            Addressed::Open(screen) => screen.change_accessibility(request),
            Addressed::Refused => Ok(()),
        }
    }

    pub(super) fn show_cursor(&mut self, mouse: PointerDevice, cursor: Cursor) {
        if let Some(screen) = self.find_present(screen_of_mouse(mouse)) {
            screen.show_pointer_icon(SystemPointerIcon::from(cursor));
        }
    }

    pub(super) fn frame_main(&self, reports: &AospReports<P>) {
        if let Some(main) = self.served.get(&self.added.main()) {
            main.frame(reports);
        }
    }

    pub(super) fn frame_requested(
        &self,
        requested: &BTreeSet<SurfaceId>,
        timing: Option<DisplayFrameTiming>,
        reports: &AospReports<P>,
    ) {
        for screen in self.served.values() {
            screen.frame_requested(requested, timing, reports);
        }
    }

    pub(super) fn into_destroying(self) -> Vec<mpsc::SyncSender<()>> {
        (self.served.into_values())
            .flat_map(ServedScreen::into_destroying)
            .collect()
    }

    fn create(
        &mut self,
        surface: SurfaceId,
        spec: Box<SurfaceSpec>,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        let output = spec.role.output().unwrap_or(self.added.main());
        let created = if let Some(screen) = self.find_present(output) {
            screen.create(surface, spec, reports)?
        } else {
            let refusal = CreateRefusal::UnknownOutput(output);
            reports.report(PlatformEvent::CreateRefused(surface, refusal));
            Created::Refused
        };
        let _created_once = self.surfaces.insert(surface, created);
        Ok(())
    }

    fn find_present(&mut self, output: OutputId) -> Option<&mut ServedScreen<P>> {
        (self.served.get_mut(&output)).filter(|screen| !screen.is_removed())
    }

    fn find_addressed(&mut self, surface: SurfaceId) -> Result<Addressed<'_, P>, AospError> {
        match self.surfaces.get(&surface) {
            Some(Created::On(output)) => (self.served.get_mut(output))
                .map(Addressed::Open)
                .ok_or(AospError::UnknownSurface(surface)),
            Some(Created::Refused) => Ok(Addressed::Refused),
            None => Err(AospError::UnknownSurface(surface)),
        }
    }

    fn forget_if_gone(&mut self, output: OutputId) {
        if (self.served.get(&output)).is_some_and(ServedScreen::is_gone) {
            let _gone_once = self.served.remove(&output);
        }
    }
}

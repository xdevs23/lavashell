// SPDX-License-Identifier: GPL-3.0-only
use super::host_window::HostWindow;
use super::surface_in_window::SurfaceInWindow;
use super::{AospError, AospReports};
use crate::input::ShownSurface;
use crate::layout_size::LayoutSize;
use crate::native_window::{NativeWindow, Presentation};
use crate::output::{DISPLAY, report_entered};
use crate::platform::vulkan_window;
use lavashell_core::frame::FrameDemand;
use lavashell_core::prelude::PixelSize;
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::Density;
use lavashell_core::window::{Edges, WindowState};
use lavashell_platform::{
    CreateRefusal, PlatformEvent, Role, SurfaceAttachment, SurfaceEvent, SurfaceRequest,
    SurfaceSpec, TimingEvent,
};
use std::collections::HashSet;
use std::sync::mpsc;

#[derive(Default)]
enum RuntimeSurface {
    #[default]
    Absent,
    Open {
        surface: SurfaceId,
        spec: Box<SurfaceSpec>,
        shown: Option<SurfaceInWindow>,
        demand: Option<FrameDemand>,
    },
    Closing(SurfaceId),
}

impl RuntimeSurface {
    fn id(&self) -> Option<SurfaceId> {
        match self {
            Self::Absent => None,
            Self::Open { surface, .. } | Self::Closing(surface) => Some(*surface),
        }
    }

    fn released(&mut self) {
        if let Self::Closing(_) = self {
            *self = Self::Absent;
        }
    }

    fn demand(&self) -> Option<FrameDemand> {
        match self {
            Self::Open { demand, .. } => *demand,
            Self::Absent | Self::Closing(_) => None,
        }
    }

    fn record_demand(&mut self, demand: FrameDemand) {
        if let Self::Open { demand: last, .. } = self {
            *last = Some(demand);
        }
    }

    fn shown(&self) -> Option<&SurfaceInWindow> {
        match self {
            Self::Open { shown, .. } => shown.as_ref(),
            Self::Absent | Self::Closing(_) => None,
        }
    }

    fn shown_mut(&mut self) -> Option<&mut SurfaceInWindow> {
        match self {
            Self::Open { shown, .. } => shown.as_mut(),
            Self::Absent | Self::Closing(_) => None,
        }
    }
}

enum Addressed {
    Open,
    Refused,
}

pub(crate) struct HostSurface {
    surface: RuntimeSurface,
    refused: HashSet<SurfaceId>,
    window: Option<HostWindow>,
    presentation: Presentation,
    density: Density,
    layout_size: Option<LayoutSize>,
    destroying: Vec<mpsc::SyncSender<()>>,
}

impl HostSurface {
    pub(crate) fn new(density: Density, presentation: Presentation) -> Self {
        Self {
            surface: RuntimeSurface::Absent,
            refused: HashSet::new(),
            window: None,
            presentation,
            density,
            layout_size: None,
            destroying: Vec::new(),
        }
    }

    pub(crate) fn execute(
        &mut self,
        request: SurfaceRequest,
        reports: &AospReports,
    ) -> Result<(), AospError> {
        match request {
            SurfaceRequest::Create { surface, spec } => {
                if let Some(shown) = self.surface.id() {
                    let refusal = CreateRefusal::OutputOccupied {
                        output: DISPLAY,
                        shown,
                    };
                    let _refused_once = self.refused.insert(surface);
                    reports.report(PlatformEvent::CreateRefused(surface, refusal));
                    return Ok(());
                }
                self.surface = RuntimeSurface::Open {
                    surface,
                    spec,
                    shown: None,
                    demand: None,
                };
                self.show(reports)
            }
            SurfaceRequest::Destroy(surface) => {
                match self.addressed(surface)? {
                    Addressed::Open => {
                        self.surface = RuntimeSurface::Closing(surface);
                        reports.attach(SurfaceAttachment::Detach(surface));
                    }
                    Addressed::Refused => {
                        let _was_refused = self.refused.remove(&surface);
                    }
                }
                Ok(())
            }
            SurfaceRequest::DetachWindow(surface) => {
                if let Addressed::Open = self.addressed(surface)? {
                    reports.attach(SurfaceAttachment::Detach(surface));
                }
                Ok(())
            }
            SurfaceRequest::Release(surface) => {
                if let Addressed::Open = self.addressed(surface)? {
                    self.surface.released();
                    for retired in self.destroying.drain(..) {
                        let _retiring_caller_may_have_left = retired.send(());
                    }
                }
                Ok(())
            }
        }
    }

    pub(crate) fn created(
        &mut self,
        window: HostWindow,
        reports: &AospReports,
    ) -> Result<(), AospError> {
        if self.window.is_some() {
            return Err(AospError::SecondWindow);
        }
        if let Some(demand) = self.surface.demand() {
            window.report_demand(demand);
        }
        self.window = Some(window);
        self.show(reports)
    }

    pub(crate) fn changed(&mut self, reports: &AospReports) -> Result<(), AospError> {
        if let (Some(shown), Some(window)) = (self.surface.shown_mut(), &self.window) {
            shown.resize(
                window_size(&window.native)?,
                self.density,
                self.layout_size,
                reports,
            )?;
        }
        Ok(())
    }

    pub(crate) fn change_density(
        &mut self,
        density: Density,
        reports: &AospReports,
    ) -> Result<(), AospError> {
        if density == self.density {
            return Ok(());
        }
        self.density = density;
        if let Some(shown) = self.surface.shown_mut() {
            shown.change_density(density, self.layout_size, reports)?;
        }
        Ok(())
    }

    pub(crate) fn change_layout_size(
        &mut self,
        layout_size: Option<LayoutSize>,
        reports: &AospReports,
    ) -> Result<(), AospError> {
        self.layout_size = layout_size;
        if let Some(shown) = self.surface.shown_mut() {
            shown.lay_out(self.density, layout_size, reports)?;
        }
        Ok(())
    }

    pub(crate) fn destroyed(&mut self, retired: mpsc::SyncSender<()>, reports: &AospReports) {
        drop(self.window.take());
        match &mut self.surface {
            RuntimeSurface::Open {
                surface,
                shown: shown @ Some(_),
                ..
            } => {
                *shown = None;
                reports.report((*surface, SurfaceEvent::WindowLost));
                self.destroying.push(retired);
            }
            RuntimeSurface::Closing(_) => self.destroying.push(retired),
            RuntimeSurface::Absent | RuntimeSurface::Open { shown: None, .. } => {
                let _retiring_caller_may_have_left = retired.send(());
            }
        }
    }

    pub(crate) fn frame(&self, reports: &AospReports) {
        if let Some(shown) = self.surface.shown() {
            reports.time(TimingEvent::DisplayReady(shown.id()));
        }
    }

    pub(crate) fn report_frame_demand(
        &mut self,
        surface: SurfaceId,
        demand: FrameDemand,
    ) -> Result<(), AospError> {
        if let Addressed::Open = self.addressed(surface)? {
            self.surface.record_demand(demand);
            if let Some(window) = &self.window {
                window.report_demand(demand);
            }
        }
        Ok(())
    }

    pub(crate) fn input_target(&self) -> Option<ShownSurface> {
        self.surface.shown()?.input_target()
    }

    pub(crate) fn into_destroying(self) -> Vec<mpsc::SyncSender<()>> {
        self.destroying
    }

    fn addressed(&self, requested: SurfaceId) -> Result<Addressed, AospError> {
        match self.surface.id() {
            Some(open) if open == requested => Ok(Addressed::Open),
            _ if self.refused.contains(&requested) => Ok(Addressed::Refused),
            open => Err(AospError::UnknownSurface { requested, open }),
        }
    }

    fn show(&mut self, reports: &AospReports) -> Result<(), AospError> {
        let (
            RuntimeSurface::Open {
                surface,
                spec,
                shown: shown @ None,
                ..
            },
            Some(host_window),
        ) = (&mut self.surface, &self.window)
        else {
            return Ok(());
        };
        let native = &host_window.native;
        let size = window_size(native)?;
        let control = native.presenting(self.presentation);
        let attach = spec.attach(*surface, vulkan_window(native), control);
        reports.attach(SurfaceAttachment::Attach(Box::new(attach)));
        let window = display_filling_window(&spec.role);
        let in_window = SurfaceInWindow::show(
            *surface,
            size,
            window,
            self.density,
            self.layout_size,
            reports,
        )?;
        report_entered(*surface, reports);
        if let Some(due_times) = host_window.due_times() {
            reports.time(TimingEvent::FramesDue {
                surface: *surface,
                due_times,
            });
        }
        *shown = Some(in_window);
        Ok(())
    }
}

fn window_size(window: &NativeWindow) -> Result<PixelSize, AospError> {
    window.size().map_err(AospError::WindowSize)
}

fn display_filling_window(role: &Role) -> Option<WindowState> {
    matches!(role, Role::Window(_)).then(|| WindowState {
        tiled: Edges::all(),
        ..WindowState::default()
    })
}

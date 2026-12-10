// SPDX-License-Identifier: GPL-3.0-only
mod accessibility;
mod error;
mod guests;
mod surface_sizing;
mod surface_window;

pub use accessibility::AccessibilityFailure;
pub use error::Error;
pub(crate) use surface_sizing::WindowFit;

use crate::accessibility::SurfaceAccessibility;
use crate::hosted_views::HostedViews;
use crate::lifecycle::Lifecycle;
use crate::reported_locals::ReportedLocals;
use lavashell_core::geometry::{PixelScale, Point, ScaledViewport, Size, Viewport};
use lavashell_core::local::LocalReport;
use lavashell_core::platform::PlatformFacts;
use lavashell_core::preferences::PreferenceOverrides;
use lavashell_core::surface::{SurfaceId, SurfaceIds};
use lavashell_core::ui::PointerButton;
use lavashell_core::units::{Density, Dp};
use lavashell_core::view::{
    InputTime, Proposal, TextMeasurer, View, measure_size_that_fits, press_window_region,
};
use lavashell_core::window::{
    ExportedWindowIdentifier, WindowRegionPress, WindowRequest, WindowState,
};
use lavashell_platform::{SurfaceEvent, SurfaceRequest};
use std::collections::BTreeMap;
use surface_sizing::SurfaceSizing;
use surface_window::SurfaceWindow;

struct Record {
    view: View,
    sizing: SurfaceSizing,
    density: Density,
    scale: PixelScale,
    lifecycle: Lifecycle,
    accessibility: SurfaceAccessibility,
    window: SurfaceWindow,
}

impl Record {
    fn configure(&mut self, width: Option<Dp>, height: Option<Dp>, window: Option<WindowState>) {
        self.sizing.configure(width, height, window);
        if let Some(state) = window {
            self.view.provide_window(self.window.configure(state));
        }
        self.lifecycle = Lifecycle::Configured;
        self.view.invalidate();
    }

    fn resize(&mut self, size: Size) {
        self.sizing
            .configure(Some(size.width), Some(size.height), None);
        self.view.invalidate();
    }

    fn export_window(&mut self, identifier: ExportedWindowIdentifier) {
        if let Some(handle) = self.window.export(identifier) {
            self.view.provide_window(handle);
        }
    }

    fn fit_window(&mut self) -> Option<WindowFit> {
        let bounds = self.view.window_bounds()?;
        let fit = self.sizing.fit(bounds, self.viewport().pixel());
        if fit == WindowFit::Resized {
            self.view.invalidate();
        }
        Some(fit)
    }

    fn change_density(&mut self, density: Density) {
        self.density = density;
        self.view.invalidate();
    }

    fn change_scale(&mut self, scale: PixelScale) {
        self.scale = scale;
        self.view.invalidate();
    }

    fn viewport(&self) -> Viewport {
        Viewport::new(self.sizing.surface(), self.density)
    }

    fn scaled_viewport(&self) -> ScaledViewport {
        ScaledViewport {
            viewport: self.viewport(),
            scale: self.scale,
        }
    }
}

pub struct SurfaceRecords {
    records: BTreeMap<SurfaceId, Record>,
    surface_ids: SurfaceIds,
    locals: ReportedLocals,
    hosted: HostedViews,
}

impl SurfaceRecords {
    #[must_use]
    pub fn new(overrides: &PreferenceOverrides, hosted: HostedViews) -> Self {
        Self {
            records: BTreeMap::new(),
            surface_ids: SurfaceIds::default(),
            locals: ReportedLocals::new(overrides),
            hosted,
        }
    }

    pub(crate) fn hosted(&self) -> &HostedViews {
        &self.hosted
    }

    pub fn open(
        &mut self,
        mut view: View,
        size: Size,
        density: Density,
        accessible_name: Option<String>,
    ) -> Result<SurfaceId, Error> {
        let id = self.surface_ids.next_id().map_err(Error::NumberSurface)?;
        view.set_accessibility_active(false);
        let record = Record {
            view,
            sizing: SurfaceSizing::new(size),
            density,
            scale: PixelScale::SQUARE,
            lifecycle: Lifecycle::Waiting,
            accessibility: SurfaceAccessibility::new(accessible_name),
            window: SurfaceWindow::default(),
        };
        let _replaced_record = self.records.insert(id, record);
        Ok(id)
    }

    pub fn handle(&mut self, surface: SurfaceId, event: &SurfaceEvent) -> Option<SurfaceRequest> {
        let hosted = self.hosted.clone();
        let record = self.open_record_mut(surface)?;
        match event {
            SurfaceEvent::Configured {
                width,
                height,
                window,
                ..
            } => record.configure(*width, *height, *window),
            SurfaceEvent::PanelApplied(_) => {}
            SurfaceEvent::Closed => return self.close(surface),
            SurfaceEvent::WindowLost => {
                record.lifecycle = Lifecycle::Waiting;
                record.window.detach();
                return Some(SurfaceRequest::DetachWindow(surface));
            }
            SurfaceEvent::WindowExported(identifier) => record.export_window(identifier.clone()),
            SurfaceEvent::DensityChanged(density) => record.change_density(*density),
            SurfaceEvent::ScaleChanged(scale) => record.change_scale(*scale),
            SurfaceEvent::Text(command) => hosted.apply_text(&mut record.view, command.clone()),
        }
        None
    }

    pub fn close(&mut self, surface: SurfaceId) -> Option<SurfaceRequest> {
        let record = self.open_record_mut(surface)?;
        record.lifecycle = Lifecycle::Closing;
        record.window.detach();
        Some(SurfaceRequest::Destroy(surface))
    }

    pub fn provide_platform(&self, platform: &PlatformFacts) {
        for (_, record) in self.open_records() {
            record.view.provide_platform(platform.clone());
        }
        self.hosted.provide_platform(platform);
    }

    pub fn provide_locals(&self, view: &View) {
        self.locals.provide_all(view);
    }

    pub fn report_local(&mut self, report: LocalReport) {
        self.locals.change(report);
    }

    pub(crate) fn provide_fresh_guest_locals(&self) {
        for fresh in self.hosted.take_fresh() {
            if let Some(view) = fresh.view() {
                self.locals.provide_all(&view.borrow());
            }
        }
    }

    pub fn provide_reported_locals(&mut self) {
        self.provide_fresh_guest_locals();
        let guests = self.hosted.live();
        let guest_views: Vec<_> = (guests.iter())
            .filter_map(|guest| Some(guest.view()?.borrow()))
            .collect();
        let open = (self.records.values()).filter(|record| record.lifecycle.is_open());
        let views = (open.map(|record| &record.view)).chain(guest_views.iter().map(|view| &**view));
        self.locals.provide_changed(views);
    }

    #[must_use]
    pub fn needs_visual_frame(&self, surface: SurfaceId, now: std::time::Duration) -> bool {
        self.needs_compose(surface) || self.needs_slot_update(surface, now)
    }

    #[must_use]
    pub fn needs_compose(&self, surface: SurfaceId) -> bool {
        self.open_view(surface).is_some_and(View::needs_compose)
    }

    #[must_use]
    pub fn needs_slot_update(&self, surface: SurfaceId, now: std::time::Duration) -> bool {
        self.open_view(surface).is_some_and(View::needs_slot_update)
            || self.hosted.needs_frame_in(surface, now)
    }

    #[must_use]
    pub fn hosted_needs_frame(&self, surface: SurfaceId, now: std::time::Duration) -> bool {
        self.hosted.needs_frame_in(surface, now)
    }

    #[must_use]
    pub fn next_deadline(&self, surface: SurfaceId) -> Option<std::time::Duration> {
        let view = self.open_view(surface).and_then(View::next_deadline);
        view.into_iter()
            .chain(self.hosted.next_deadline_in(surface))
            .min()
    }

    pub fn retire(&mut self, surface: SurfaceId) {
        drop(self.records.remove(&surface));
    }

    pub(crate) fn lifecycle(&self, surface: SurfaceId) -> Option<Lifecycle> {
        (self.records.get(&surface)).map(|record| record.lifecycle)
    }

    #[must_use]
    pub fn open_view(&self, surface: SurfaceId) -> Option<&View> {
        self.open_record(surface).map(|record| &record.view)
    }

    pub fn open_view_mut(&mut self, surface: SurfaceId) -> Option<&mut View> {
        self.open_record_mut(surface).map(|record| &mut record.view)
    }

    #[must_use]
    pub fn open_viewport(&self, surface: SurfaceId) -> Option<Viewport> {
        (self.open_scaled_viewport(surface)).map(|scaled| scaled.viewport)
    }

    #[must_use]
    pub fn open_scaled_viewport(&self, surface: SurfaceId) -> Option<ScaledViewport> {
        self.open_record(surface).map(Record::scaled_viewport)
    }

    pub fn view_mut(&mut self, surface: SurfaceId) -> Option<&mut View> {
        (self.records.get_mut(&surface)).map(|record| &mut record.view)
    }

    #[must_use]
    pub fn is_open(&self, surface: SurfaceId) -> bool {
        self.open_record(surface).is_some()
    }

    #[must_use]
    pub fn is_configured(&self, surface: SurfaceId) -> bool {
        (self.records.get(&surface)).is_some_and(|record| record.lifecycle.is_configured())
    }

    pub(crate) fn resize(&mut self, surface: SurfaceId, size: Size) {
        if let Some(record) = self.open_record_mut(surface) {
            record.resize(size);
        }
    }

    pub(crate) fn fit_window(&mut self, surface: SurfaceId) -> Option<WindowFit> {
        self.open_record_mut(surface)?.fit_window()
    }

    pub(crate) fn press_window_region(
        &mut self,
        surface: SurfaceId,
        at: Point,
        button: PointerButton,
        time: InputTime,
    ) -> Option<WindowRegionPress> {
        press_window_region(&mut self.open_record_mut(surface)?.view, at, button, time)
    }

    pub(crate) fn take_window_requests(&self) -> Vec<(SurfaceId, WindowRequest)> {
        (self.open_records())
            .flat_map(|(surface, record)| {
                (record.window.take_requests().into_iter()).map(move |request| (surface, request))
            })
            .collect()
    }

    #[must_use]
    pub fn any_open(&self) -> bool {
        (self.records.values()).any(|record| record.lifecycle.is_open())
    }

    fn open_record(&self, surface: SurfaceId) -> Option<&Record> {
        (self.records.get(&surface)).filter(|record| record.lifecycle.is_open())
    }

    fn open_record_mut(&mut self, surface: SurfaceId) -> Option<&mut Record> {
        (self.records.get_mut(&surface)).filter(|record| record.lifecycle.is_open())
    }

    fn open_records(&self) -> impl Iterator<Item = (SurfaceId, &Record)> {
        (self.records.iter())
            .filter(|(_, record)| record.lifecycle.is_open())
            .map(|(&surface, record)| (surface, record))
    }

    fn open_records_mut(&mut self) -> impl Iterator<Item = (SurfaceId, &mut Record)> {
        (self.records.iter_mut())
            .filter(|(_, record)| record.lifecycle.is_open())
            .map(|(&surface, record)| (surface, record))
    }
}

pub fn measure_content(
    view: &mut View,
    proposal: Proposal,
    text: &mut impl TextMeasurer,
) -> Result<Size, Error> {
    measure_size_that_fits(view, proposal, text).map_err(Error::MeasureView)
}

#[cfg(test)]
pub(crate) mod test_error;
#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell::frame_report::{FrameStage, FrameTiming, PresentationFlag};
use lavashell::prelude::*;
use lavashell_enum_values::FlagSet;
use serde::Serialize;
use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    rc::Rc,
};

pub fn run(app: App) -> Result<(), Error> {
    logged(app, None)
}

pub fn run_observed(app: App, observer: impl FnMut(FrameReport) + 'static) -> Result<(), Error> {
    logged(app, Some(Box::new(observer)))
}

fn logged(app: App, observer: Option<Box<dyn FnMut(FrameReport)>>) -> Result<(), Error> {
    let (app, log) = FrameLog::observed(app, observer);
    on_platform(app)?;
    log.write()
}

fn on_platform(app: App) -> Result<(), Error> {
    lavashell::run(app).map_err(Error::App)
}

pub struct FrameLog {
    path: Option<OsString>,
    rows: Rc<RefCell<Vec<FrameRow>>>,
}

impl FrameLog {
    #[must_use]
    pub fn start(app: App) -> (App, Self) {
        Self::observed(app, None)
    }

    fn observed(app: App, mut observer: Option<Box<dyn FnMut(FrameReport)>>) -> (App, Self) {
        let frame_log = Self {
            path: std::env::var_os("LAVASHELL_FRAME_LOG"),
            rows: Rc::default(),
        };
        let app = app.frame_timing(frame_log.frame_timing());
        let log = (frame_log.path.is_some()).then(|| frame_log.rows.clone());
        let app = if observer.is_some() || log.is_some() {
            app.frame_observer(move |report| {
                if let Some(log) = &log {
                    log.borrow_mut().push(FrameRow::from(&report));
                }
                if let Some(observer) = &mut observer {
                    observer(report);
                }
            })
        } else {
            app
        };
        (app, frame_log)
    }

    #[must_use]
    pub fn frame_timing(&self) -> FrameTiming {
        match self.path {
            Some(_) => FrameTiming::Measured,
            None => FrameTiming::Off,
        }
    }

    pub fn write(self) -> Result<(), Error> {
        match self.path {
            Some(path) => write_frame_rows(&path, &self.rows.borrow()),
            None => Ok(()),
        }
    }
}

fn write_frame_rows(path: &OsStr, rows: &[FrameRow]) -> Result<(), Error> {
    let mut file = csv::Writer::from_path(path).map_err(Error::CreateFrameLog)?;
    for row in rows {
        file.serialize(row).map_err(Error::WriteFrameReport)?;
    }
    file.flush().map_err(Error::FlushFrameLog)
}

#[derive(Serialize)]
struct FrameRow {
    surface: u64,
    sequence: u64,
    stage: FrameStage,
    now_ns: u128,
    sample_ns: u128,
    observed_ns: u128,
    refresh_ns: Option<u128>,
    mapped_timestamp: u8,
    vsync: Option<u8>,
    hardware_clock: Option<u8>,
    hardware_completion: Option<u8>,
    zero_copy: Option<u8>,
    animation_delta_ns: Option<u128>,
    display_delta_ns: Option<u128>,
    animation_error_ns: Option<i128>,
    view_cpu_ns: Option<u128>,
    render_cpu_ns: Option<u128>,
    cpu_clock_failed: Option<u8>,
    root_compositions: Option<u64>,
    component_compositions: Option<u64>,
    painted_components: Option<u64>,
    reused_components: Option<u64>,
    measured_components: Option<u64>,
    reused_layouts: Option<u64>,
    cache_hits: Option<u64>,
    cache_misses: Option<u64>,
    uncached_leaves: Option<u64>,
    skipped_leaves: Option<u64>,
    cache_bytes: Option<usize>,
    damaged_pixels: Option<u64>,
    draw_failures: Option<u64>,
    scene_generation: Option<u64>,
    gpu_sequence: Option<u64>,
    gpu_ns: Option<u128>,
}

impl From<&FrameReport> for FrameRow {
    fn from(report: &FrameReport) -> Self {
        let has = |flag| report.flags.map(|flags| u8::from(flags.contains(flag)));
        let metrics = report.metrics;
        let submission = report.submission.as_ref();
        let view = submission.map(|s| s.view);
        let render = submission.map(|s| s.render);
        let gpu = submission.and_then(|s| s.gpu);
        let view_cpu = submission.map(|s| s.view_cpu_time);
        let render_cpu = submission.map(|s| s.render_cpu_time);
        Self {
            surface: report.surface.get(),
            sequence: report.timing.sequence,
            stage: report.stage,
            now_ns: report.timing.now.as_nanos(),
            sample_ns: report.timing.presentation.as_nanos(),
            observed_ns: report.observed.as_nanos(),
            refresh_ns: report.timing.refresh.map(|r| r.as_nanos()),
            mapped_timestamp: u8::from(report.presentation_time.is_some()),
            vsync: has(PresentationFlag::Vsync),
            hardware_clock: has(PresentationFlag::HardwareClock),
            hardware_completion: has(PresentationFlag::HardwareCompletion),
            zero_copy: has(PresentationFlag::ZeroCopy),
            animation_delta_ns: metrics.map(|m| m.animation_step.as_nanos()),
            display_delta_ns: metrics.map(|m| m.display_step.as_nanos()),
            animation_error_ns: metrics.map(|m| m.animation_error_ns),
            view_cpu_ns: view_cpu.and_then(Result::ok).map(|time| time.as_nanos()),
            render_cpu_ns: render_cpu.and_then(Result::ok).map(|time| time.as_nanos()),
            cpu_clock_failed: submission
                .map(|s| u8::from(s.view_cpu_time.is_err() || s.render_cpu_time.is_err())),
            root_compositions: view.map(|v| v.root_compositions),
            component_compositions: view.map(|v| v.component_compositions),
            painted_components: view.map(|v| v.painted_components),
            reused_components: view.map(|v| v.reused_components),
            measured_components: view.map(|v| v.measured_components),
            reused_layouts: view.map(|v| v.reused_layouts),
            cache_hits: render.map(|r| r.cache_hits),
            cache_misses: render.map(|r| r.cache_misses),
            uncached_leaves: render.map(|r| r.uncached_leaves),
            skipped_leaves: render.map(|r| r.skipped_leaves),
            cache_bytes: render.map(|r| r.cache_bytes),
            damaged_pixels: render.map(|r| r.damaged_pixels),
            draw_failures: submission.map(|s| s.draw_failures.total()),
            scene_generation: submission.and_then(|s| s.scene),
            gpu_sequence: gpu.map(|gpu| gpu.sequence),
            gpu_ns: gpu.map(|gpu| gpu.elapsed.as_nanos()),
        }
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::ViewActor;
use super::open_surfaces::OpenSurfaces;
use lavashell_core::view::{SlotUpdate, frame_into_at, update_slots_into_at};

use crate::frame_report::{FrameReport, Submission};
use crate::panels::{PanelContent, PanelFit, PanelFrames, PanelRequests};
use crate::renderer_actor::{Rendered, RendererInput};
use crate::scene_pipeline::{FrameStatus, SceneSink};
use crate::scheduler::{FrameKind, FrameSequence, SchedulerInput};
use crate::shape::SurfaceShape;
use crate::shape_geometry::ShapeGeometry;
use crate::surface_records::WindowFit;
use crate::view_actions::ActionBatch;
use crate::view_actor::{Stopped, ViewError};
use lavashell_actor::Closed;
use lavashell_core::frame::{FrameStage, FrameTime, ThreadCpuClockError, ThreadCpuStamp};
use lavashell_core::geometry::{Rect, ScaledViewport, Size, Viewport};
use lavashell_core::output::OutputInfo;
use lavashell_core::surface::{SurfaceChange, SurfaceId};
use lavashell_core::view::{Failures, FrameError, View};
use lavashell_platform::{
    Drawn, FrameOutcome, PanelRequest, PlatformRequest, RenderedPlatform, SurfaceContents,
};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct FrameStart {
    started_at: Duration,
    view_cpu: Option<Result<Duration, ThreadCpuClockError>>,
    timing: FrameTime,
    scaled_viewport: ScaledViewport,
    panel_frames: PanelFrames,
}

impl FrameStart {
    fn composed(self) -> ComposedFrame {
        ComposedFrame {
            timing: self.timing,
            viewport: self.scaled_viewport.viewport,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ComposedFrame {
    pub(crate) timing: FrameTime,
    pub(crate) viewport: Viewport,
}

pub(super) struct StateCommit {
    pub(super) composed: Option<ComposedFrame>,
    pub(super) panel: Option<PanelRequests>,
}

#[derive(Clone, Copy)]
enum FrameProgress {
    Idle,
    Composed(FrameStart),
    Drawing {
        start: FrameStart,
        panel: Option<PanelRequests>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewChange {
    Changed,
    Unchanged,
}

#[derive(Clone, Copy)]
struct LastFrame {
    scaled_viewport: ScaledViewport,
    contents: SurfaceContents,
}

pub(super) struct ViewSurface {
    pub(super) composition_order: i32,
    frame: FrameProgress,
    last_frame: Option<LastFrame>,
    committing: Option<StateCommit>,
    output: Option<OutputInfo>,
    shape: SurfaceShape,
}

impl ViewSurface {
    pub(super) fn new(shape: SurfaceShape, composition_order: i32) -> Self {
        Self {
            composition_order,
            frame: FrameProgress::Idle,
            last_frame: None,
            committing: None,
            output: None,
            shape,
        }
    }

    pub(super) fn forget_window(&mut self) {
        self.last_frame = None;
        self.shape.forget_key();
    }

    pub(super) fn needs_visual_frame(&self, view_needs_frame: bool) -> bool {
        view_needs_frame || self.shape.needs_frame()
    }

    pub(super) fn contents(&self, scaled_viewport: ScaledViewport) -> SurfaceContents {
        match self.last_frame {
            Some(last) if last.scaled_viewport == scaled_viewport => last.contents,
            _ => SurfaceContents::Outdated,
        }
    }

    pub(super) fn panel_content(&self, size: Size) -> PanelContent {
        PanelContent {
            size,
            input: self.shape.accepts_input(),
        }
    }

    pub(super) fn start_commit(&mut self, panel: Option<PanelRequests>) {
        let composed = match self.frame {
            FrameProgress::Composed(start) => {
                self.frame = FrameProgress::Idle;
                Some(start.composed())
            }
            FrameProgress::Idle | FrameProgress::Drawing { .. } => None,
        };
        self.committing = Some(StateCommit { composed, panel });
    }

    pub(super) fn abandon_frame(&mut self) {
        self.frame = FrameProgress::Idle;
    }

    pub(super) fn finish_commit(&mut self) -> Option<StateCommit> {
        self.committing.take()
    }

    pub(super) fn finish_drawing(
        &mut self,
        scaled_viewport: ScaledViewport,
        contents: SurfaceContents,
        time: FrameTime,
    ) -> Option<(FrameStart, Option<PanelRequests>)> {
        self.last_frame = Some(LastFrame {
            scaled_viewport,
            contents,
        });
        let FrameProgress::Drawing { start, panel } = self.frame else {
            return None;
        };
        if start.timing.sequence != time.sequence {
            return None;
        }
        self.frame = FrameProgress::Idle;
        Some((start, panel))
    }
}

impl<P: RenderedPlatform> ViewActor<P> {
    pub(super) fn render(&mut self) -> Result<(), ViewError> {
        self.execute_surface_requests()?;
        self.commit_built_states()?;
        self.submit_transfers()?;
        self.surfaces.records_mut().deliver_to_guests();
        self.accessibility_updates()?;
        let mut actions = self.action_queue.take_batch();
        let order = self.surfaces.composition_order();
        self.advance_scene()?;
        let mut started = self.pacing.take_started_frames();
        let mut composed = false;
        for &id in &order {
            let Some((kind, timing)) = started.remove(&id) else {
                continue;
            };
            if !self.surfaces.records().is_configured(id) {
                continue;
            }
            match kind {
                FrameKind::Compose => {
                    if !composed {
                        self.notify_frame(timing);
                        composed = true;
                    }
                    self.compose_surface(id, timing, &mut actions)?;
                }
                FrameKind::Slots => {
                    self.update_surface_slots(id, timing, &mut actions, &mut composed)?;
                }
                FrameKind::Render => self.render_surface(id, timing)?,
            }
        }
        self.action_queue.requeue(actions);
        self.surfaces.records().release_ungrafted_guests();
        for &id in &order {
            let queued = self.action_queue.has_pending_for(id);
            self.want_frame(id, queued);
        }
        Ok(())
    }

    fn want_frame(&self, id: SurfaceId, actions_queued: bool) {
        if let Some(wants) = self
            .surfaces
            .wanted_frame(id, actions_queued, self.clock.now())
        {
            self.schedule(wants);
        }
    }

    fn advance_scene(&self) -> Result<(), ViewError> {
        if self.pacing.scene_due(self.clock.now())
            && let Some(scaled_viewport) = self.surfaces.first_configured_scaled_viewport()
            && let Some(renderer) = self.actors.renderer()
        {
            renderer.send(RendererInput::AdvanceScene(scaled_viewport))?;
        }
        Ok(())
    }

    fn notify_frame(&mut self, timing: FrameTime) {
        let since_last_tick = self.pacing.tick(self.clock.now());
        if let Some(tick) = self.observers.tick.as_mut() {
            tick(since_last_tick);
        }
        if let Some(callback) = self.observers.frame.as_mut() {
            callback(timing);
        }
    }

    fn update_surface_slots(
        &mut self,
        id: SurfaceId,
        timing: FrameTime,
        actions: &mut ActionBatch,
        composed: &mut bool,
    ) -> Result<(), ViewError> {
        let started_at = self.clock.now();
        let cpu = self.observers.start_reported_cpu_time();
        let fallback = |actor: &mut Self,
                        actions: &mut ActionBatch,
                        composed: &mut bool|
         -> Result<(), ViewError> {
            if !*composed {
                actor.notify_frame(timing);
                *composed = true;
            }
            actor.compose_surface_with_cpu(id, timing, actions, started_at, cpu)
        };
        if actions.has_pending_for(id) {
            return fallback(self, actions, composed);
        }
        let updated = {
            let mut sink = self.actors.scene.sink(id, None);
            let (view, viewport) = self.surfaces.open_view(id)?;
            if !sink.any_frame_ended() || view.needs_compose() {
                SlotUpdate::NeedsCompose
            } else if view.needs_slot_update() {
                match update_slots_into_at(view, viewport, timing, &mut sink) {
                    Ok(update) => update,
                    Err(FrameError::Sink(Closed)) => {
                        return Err(ViewError::Stopped(Stopped::Scene));
                    }
                    Err(error) => {
                        warn_whole_scene_next(&error);
                        SlotUpdate::NeedsCompose
                    }
                }
            } else {
                SlotUpdate::Updated
            }
        };
        if updated == SlotUpdate::NeedsCompose {
            return fallback(self, actions, composed);
        }
        if self
            .surfaces
            .records()
            .hosted_needs_frame(id, self.clock.now())
        {
            self.shaper.start_frame(id);
            self.compose_guests(id, timing)?;
        }
        let sequence = Some(FrameSequence(timing.sequence));
        let status = self
            .actors
            .scene
            .sink(id, sequence)
            .end_state_frame()
            .map_err(|Closed| ViewError::Stopped(Stopped::Scene))?;
        self.show_changed_cursors(id)?;
        let panel_frames = self.surfaces.panel_frames(id);
        let (surface, scaled_viewport) = self.surfaces.open_surface(id)?;
        surface.frame = FrameProgress::Composed(FrameStart {
            started_at,
            view_cpu: cpu.map(|stamp| stamp.and_then(ThreadCpuStamp::elapsed)),
            timing,
            scaled_viewport,
            panel_frames,
        });
        self.publish_accessibility(id)?;
        if status == FrameStatus::Open {
            self.schedule(SchedulerInput::Built {
                surface: id,
                sequence,
            });
        }
        Ok(())
    }

    fn compose_surface(
        &mut self,
        id: SurfaceId,
        timing: FrameTime,
        actions: &mut ActionBatch,
    ) -> Result<(), ViewError> {
        let started_at = self.clock.now();
        let cpu = self.observers.start_reported_cpu_time();
        self.compose_surface_with_cpu(id, timing, actions, started_at, cpu)
    }

    fn compose_surface_with_cpu(
        &mut self,
        id: SurfaceId,
        timing: FrameTime,
        actions: &mut ActionBatch,
        started_at: Duration,
        cpu: Option<Result<ThreadCpuStamp, ThreadCpuClockError>>,
    ) -> Result<(), ViewError> {
        let (change, window) = self.compose_fitted_view(id, timing, actions)?;
        self.update_panel_after_compose(id, change, timing, actions)?;
        self.compose_guests(id, timing)?;
        self.show_changed_cursors(id)?;
        let shape_changes = self.update_shape(id)?;
        let window_geometry = window.map(SurfaceChange::WindowGeometry);
        let configure = self.surfaces.take_answered_configure(id);
        let panel_frames = self.surfaces.panel_frames(id);
        let sequence = Some(FrameSequence(timing.sequence));
        let sink = self.actors.scene.sink(id, sequence);
        let changes = (shape_changes.into_iter())
            .chain(window_geometry)
            .chain(configure);
        let status = send_surface_state(sink, &self.surfaces, id, changes)?;
        let (surface, scaled_viewport) = self.surfaces.open_surface(id)?;
        surface.frame = FrameProgress::Composed(FrameStart {
            started_at,
            view_cpu: cpu.map(|stamp| stamp.and_then(ThreadCpuStamp::elapsed)),
            timing,
            scaled_viewport,
            panel_frames,
        });
        self.publish_accessibility(id)?;
        if status == FrameStatus::Open {
            self.schedule(SchedulerInput::Built {
                surface: id,
                sequence,
            });
        }
        Ok(())
    }

    fn show_changed_cursors(&mut self, id: SurfaceId) -> Result<(), ViewError> {
        let Some(cursor) = self.surfaces.records().cursor(id) else {
            return Ok(());
        };
        for request in self.input.changed_cursors(id, cursor) {
            self.request(PlatformRequest::Input(request))?;
        }
        Ok(())
    }

    fn compose_fitted_view(
        &mut self,
        id: SurfaceId,
        timing: FrameTime,
        actions: &mut ActionBatch,
    ) -> Result<(ViewChange, Option<Rect>), ViewError> {
        let mut change = self.compose_view(id, timing, actions)?;
        loop {
            match self.surfaces.records_mut().fit_window(id) {
                Some(WindowFit::Resized) => change = self.compose_view(id, timing, actions)?,
                Some(WindowFit::Fits(bounds)) => return Ok((change, Some(bounds))),
                None => return Ok((change, None)),
            }
        }
    }

    fn compose_view(
        &mut self,
        id: SurfaceId,
        timing: FrameTime,
        actions: &mut ActionBatch,
    ) -> Result<ViewChange, ViewError> {
        self.shaper.start_frame(id);
        let (view, viewport) = self.surfaces.open_view(id)?;
        let mut failed = |failures| self.observers.report_failures(id, failures);
        let mut frame = |view: &mut View, sink: &mut SceneSink<'_>| {
            frame_into_at(view, viewport, &mut self.shaper.surface(id), timing, sink)
        };
        let mut change = if view.needs_visual_frame() {
            ViewChange::Changed
        } else {
            ViewChange::Unchanged
        };
        send_frame(
            view,
            self.actors.scene.sink(id, None),
            &mut failed,
            &mut frame,
        )?;
        actions.run(id, view);
        if view.needs_immediate_visual_frame() {
            change = ViewChange::Changed;
            send_frame(
                view,
                self.actors.scene.sink(id, None),
                &mut failed,
                &mut frame,
            )?;
        }
        Ok(change)
    }

    fn update_panel_after_compose(
        &mut self,
        id: SurfaceId,
        change: ViewChange,
        timing: FrameTime,
        actions: &mut ActionBatch,
    ) -> Result<(), ViewError> {
        if change == ViewChange::Changed {
            self.surfaces
                .measure_panel(id, &mut self.shaper.surface(id))?;
        }
        if let Some(keyboard) = self.surfaces.update_panel(id) {
            let request = PanelRequest::SetKeyboard(id, keyboard);
            self.request(PlatformRequest::Panel(request))?;
        }
        if self.surfaces.fit_panel(id) == PanelFit::Resized {
            let _resized_view_is_changed = self.compose_view(id, timing, actions)?;
        }
        Ok(())
    }

    fn update_shape(&mut self, id: SurfaceId) -> Result<Vec<SurfaceChange>, ViewError> {
        let (surface, scaled_viewport) = self.surfaces.open_surface(id)?;
        let Viewport { size, density } = scaled_viewport.viewport;
        let mut outline = None;
        let shape_changes = surface.shape.update(size, density, |shape_outline| {
            let geometry = ShapeGeometry::new(shape_outline, size)?;
            outline = Some(geometry.clip);
            Ok::<_, ViewError>(geometry.input_cells)
        })?;
        let Some(shape_changes) = shape_changes else {
            return Ok(Vec::new());
        };
        if let Some(renderer) = self.actors.renderer() {
            let bounding_paint = outline.map(|path| surface.shape.outline_bounding_paint(path));
            if surface.shape.blurs_backdrops() {
                renderer.send(RendererInput::BackdropBlur {
                    surface: id,
                    window_outline: bounding_paint.clone().flatten(),
                })?;
            }
            if let Some(outline) = bounding_paint {
                renderer.send(RendererInput::Outline {
                    surface: id,
                    outline,
                })?;
            }
        }
        Ok(shape_changes)
    }

    fn render_surface(&mut self, id: SurfaceId, timing: FrameTime) -> Result<(), ViewError> {
        let Some(renderer) = self.actors.renderer() else {
            self.schedule(SchedulerInput::Unrendered {
                surface: id,
                frame: timing,
            });
            return Ok(());
        };
        let built = self.actors.scene.built(id);
        let panel = self.surfaces.panel_requests(id, &built.state);
        let panel_frames = self.surfaces.panel_frames(id);
        let started_at = self.clock.now();
        let (surface, scaled_viewport) = self.surfaces.open_surface(id)?;
        let start = match surface.frame {
            FrameProgress::Composed(composed) => composed,
            FrameProgress::Idle | FrameProgress::Drawing { .. } => FrameStart {
                started_at,
                view_cpu: Some(Ok(Duration::ZERO)),
                timing,
                scaled_viewport,
                panel_frames,
            },
        };
        if start.panel_frames == PanelFrames::Held {
            self.surfaces.abandon_frame(id);
            self.schedule(SchedulerInput::Unrendered {
                surface: id,
                frame: timing,
            });
            return Ok(());
        }
        surface.frame = FrameProgress::Drawing { start, panel };
        renderer.send(RendererInput::Render {
            surface: id,
            time: start.timing,
            scaled_viewport: start.scaled_viewport,
            built,
        })?;
        Ok(())
    }

    pub(super) fn rendered(&mut self, rendered: Rendered) {
        let Rendered {
            surface: id,
            time,
            scaled_viewport,
            drawn,
            contents,
            next_change,
            cpu_time,
        } = rendered;
        let outcome = drawn.outcome;
        let finished = (self.surfaces).rendered(id, scaled_viewport, contents, time, outcome);
        if let Some(start) = finished {
            self.report_frame(id, drawn, start, cpu_time);
        }
        self.schedule(SchedulerInput::Published {
            surface: id,
            next_change,
        });
        self.schedule(SchedulerInput::Rendered {
            surface: id,
            frame: time,
            outcome,
            cost: cpu_time,
        });
    }

    fn report_frame(
        &mut self,
        id: SurfaceId,
        drawn: Drawn,
        start: FrameStart,
        render_cpu: Result<Duration, ThreadCpuClockError>,
    ) {
        let Some((surface, view)) = self.surfaces.open_surface_and_view(id) else {
            return;
        };
        self.observers.observe_view(id, start.composed(), view);
        if let Some(info) = drawn.output
            && surface.output != Some(info)
        {
            surface.output = Some(info);
            if let Some(observer) = &mut self.observers.output {
                observer(id, info);
            }
        }
        match drawn.outcome {
            FrameOutcome::Shown => {}
            FrameOutcome::Stale => {
                view.invalidate();
                return;
            }
            FrameOutcome::Pending | FrameOutcome::EmptySurface => return,
        }
        view.record_presentation(start.timing.presentation);
        let observed = self.clock.now();
        if let Some(hints) = &mut self.frame_work_hints {
            hints.report_work(observed.saturating_sub(start.started_at));
        }
        if let Some(observer) = &mut self.observers.frame_report
            && let Some(view_cpu) = start.view_cpu
        {
            observer(FrameReport {
                surface: id,
                timing: start.timing,
                stage: FrameStage::Submitted,
                observed,
                presentation_time: None,
                presented_refresh: None,
                metrics: None,
                flags: None,
                submission: Some(Submission {
                    view_cpu_time: view_cpu,
                    render_cpu_time: render_cpu,
                    view: view.stats(),
                    render: drawn.stats,
                    draw_failures: drawn.draw_failures,
                    scene: drawn.scene_generation,
                    gpu: drawn.gpu,
                }),
            });
        }
    }
}

pub(super) fn send_frame(
    view: &mut View,
    mut sink: SceneSink<'_>,
    failed: impl FnOnce(Failures),
    frame: impl FnOnce(&mut View, &mut SceneSink<'_>) -> Result<Failures, FrameError<Closed>>,
) -> Result<(), ViewError> {
    let shows_scene = sink.any_frame_ended();
    finish_frame(frame(view, &mut sink), shows_scene, failed)
}

pub(super) fn finish_frame(
    framed: Result<Failures, FrameError<Closed>>,
    shows_scene: bool,
    failed: impl FnOnce(Failures),
) -> Result<(), ViewError> {
    match framed {
        Ok(failures) => {
            failed(failures);
            Ok(())
        }
        Err(FrameError::Sink(Closed)) => Err(ViewError::Stopped(Stopped::Scene)),
        Err(error) if shows_scene => {
            warn_whole_scene_next(&error);
            Ok(())
        }
        Err(error) => Err(ViewError::ShowScene(error)),
    }
}

fn warn_whole_scene_next(error: impl std::error::Error) {
    log::warn!(
        "a frame failed, and the whole scene is sent with the next frame: {}",
        lavashell_error_chain::message_chain(error)
    );
}

pub(super) fn send_surface_state(
    mut sink: SceneSink<'_>,
    surfaces: &OpenSurfaces,
    id: SurfaceId,
    changes: impl IntoIterator<Item = SurfaceChange>,
) -> Result<FrameStatus, ViewError> {
    let stopped = |Closed| ViewError::Stopped(Stopped::Scene);
    for change in changes
        .into_iter()
        .chain(surfaces.panel_geometry_change(id))
    {
        sink.set_state(change).map_err(stopped)?;
    }
    sink.end_state_frame().map_err(stopped)
}

#[cfg(test)]
mod tests;

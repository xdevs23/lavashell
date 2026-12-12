// SPDX-License-Identifier: GPL-3.0-only
use super::super::ViewActor;
use super::super::open_surfaces::OpenSurfaces;
use crate::panels::PanelFit;
use crate::renderer_actor::RendererInput;
use crate::scene_pipeline::{FrameStatus, SceneSink};
use crate::shape_geometry::ShapeGeometry;
use crate::surface_records::WindowFit;
use crate::view_actions::ActionBatch;
use crate::view_actor::{Stopped, ViewError};
use lavashell_actor::Closed;
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::{Rect, Viewport};
use lavashell_core::surface::{SurfaceChange, SurfaceId};
use lavashell_core::view::{Failures, FrameError, View, frame_into_at};
use lavashell_platform::{PanelRequest, PlatformRequest, RenderedPlatform};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewChange {
    Changed,
    Unchanged,
}

impl<P: RenderedPlatform> ViewActor<P> {
    pub(super) fn compose_fitted_view(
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

    pub(super) fn compose_view(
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

    pub(super) fn update_panel_after_compose(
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

    pub(super) fn update_shape(&mut self, id: SurfaceId) -> Result<Vec<SurfaceChange>, ViewError> {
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
}

pub(in crate::view_actor) fn send_frame(
    view: &mut View,
    mut sink: SceneSink<'_>,
    failed: impl FnOnce(Failures),
    frame: impl FnOnce(&mut View, &mut SceneSink<'_>) -> Result<Failures, FrameError<Closed>>,
) -> Result<(), ViewError> {
    let shows_scene = sink.any_frame_ended();
    finish_frame(frame(view, &mut sink), shows_scene, failed)
}

pub(in crate::view_actor) fn finish_frame(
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

pub(super) fn warn_whole_scene_next(error: impl std::error::Error) {
    log::warn!(
        "a frame failed, and the whole scene is sent with the next frame: {}",
        lavashell_error_chain::message_chain(error)
    );
}

pub(in crate::view_actor) fn send_surface_state(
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

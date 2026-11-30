// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::gradient::{Gradient, GradientKind};
use lavashell_core::prelude::Point;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::DrawFailure;

#[derive(Debug, thiserror::Error)]
#[error("the test control refuses the pixels of its first frame")]
struct PixelsRefused;

impl NamesNextStep for PixelsRefused {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

#[derive(Default)]
struct RefusingFirstPixels {
    refused: bool,
}

impl SurfaceControl for RefusingFirstPixels {
    type Error = PixelsRefused;
    type Message = Infallible;

    fn receive(&mut self, message: Infallible) {
        match message {}
    }

    fn painted(&mut self, _: &PresentFrame, _: &ReadbackPixels) -> Result<(), PixelsRefused> {
        if self.refused {
            return Ok(());
        }
        self.refused = true;
        Err(PixelsRefused)
    }
}

fn stopless_fill(viewport: Viewport) -> DrawCommand {
    let stopless = Gradient::new(
        GradientKind::Linear {
            from: Point::new(Dp::ZERO, Dp::ZERO),
            to: Point::new(Dp::new(8.0), Dp::ZERO),
        },
        Vec::new(),
    );
    DrawCommand::Fill {
        shape: Rect::from_size(viewport.size).into(),
        brush: stopless.into(),
    }
}

#[test]
fn a_drawn_frame_counts_each_kind_of_draw_the_renderer_left_out_of_it() -> Result<(), TestError> {
    let mut state: RendererState<WorkingCapture> = RendererState::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup(),
    )?;
    state.attach(Attach {
        surface: SURFACE,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: WorkingCapture::default(),
    })?;
    let surface_state = SurfaceState::default();
    let first = frame(1, &surface_state);
    let snapshot = SceneTree::with_leaf([stopless_fill(viewport())])?.snapshot();

    let drawn = state.draw(SURFACE, first, &snapshot)?;

    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(
        drawn.draw_failures.count(DrawFailure::GradientWithoutStops),
        1
    );
    assert_eq!(drawn.draw_failures.total(), 1);
    Ok(())
}

#[test]
fn a_failed_frame_leaves_the_draws_left_out_of_it_to_no_later_frame() -> Result<(), TestError> {
    let mut state: RendererState<RefusingFirstPixels> = RendererState::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup(),
    )?;
    state.attach(Attach {
        surface: SURFACE,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: RefusingFirstPixels::default(),
    })?;
    let surface_state = SurfaceState::default();
    let refused = SceneTree::with_leaf([stopless_fill(viewport())])?.snapshot();
    let white = Brush::Solid(Color::WHITE);
    let drawable = DrawCommand::Fill {
        shape: Rect::from_size(viewport().size).into(),
        brush: white,
    };
    let drawable = SceneTree::with_leaf([drawable])?.snapshot();

    let failed = state.draw(SURFACE, frame(1, &surface_state), &refused);
    let drawn = state.draw(SURFACE, frame(2, &surface_state), &drawable);

    assert!(
        matches!(
            failed,
            Err(DrawError::Frame(FrameError::Control(PixelsRefused)))
        ),
        "{failed:?}"
    );
    let reported = (drawn.as_ref()).map(|drawn| (drawn.outcome, drawn.draw_failures.total()));
    assert!(
        matches!(reported, Ok((FrameOutcome::Shown, 0))),
        "{reported:?}"
    );
    Ok(())
}

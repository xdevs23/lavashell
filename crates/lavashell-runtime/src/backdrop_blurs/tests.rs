// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::{TestError, TestResult};
use lavashell_core::effects::Backdrop;
use lavashell_core::geometry::{Axis, Viewport};
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_core::scene::SceneBuilder;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::SurfaceField;
use lavashell_core::units::{Density, Dp, DpExt};
use lavashell_core::view::View;
use lavashell_core::view::frame_into;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::{NoText, WithoutFailures, issued_surface_id};
use std::time::Duration;

const SIZE: Size = Size::new(Dp::new(200.0), Dp::new(120.0));

fn layer() -> Result<SurfaceId, IdsExhausted> {
    issued_surface_id(4)
}

#[derive(Clone)]
struct Card {
    x: State<f64>,
    y: State<f64>,
    width: State<f64>,
    opacity: State<f64>,
    mounted: State<bool>,
}

impl Card {
    fn new() -> Self {
        Self {
            x: State::new(20.0),
            y: State::new(10.0),
            width: State::new(80.0),
            opacity: State::new(1.0),
            mounted: State::new(true),
        }
    }

    fn compose(&self, clip_height: Option<Dp>) -> TestResult<View> {
        let card = self.clone();
        let effect = Backdrop::blur(12.dp())?;
        Ok(View::new(lavashell_test_fixtures::facts(), move |ui| {
            let floating = Modifier::new().fill_max_width().fill_max_height();
            ui.layout(Axis::Vertical, floating, |ui| {
                let clipped = match clip_height {
                    Some(height) => Modifier::new().fill_max_width().height(height).clip(0.dp()),
                    None => Modifier::new().fill_max_width().fill_max_height(),
                };
                ui.layout(Axis::Vertical, clipped, |ui| {
                    if card.mounted.get() {
                        let glass = Modifier::new()
                            .offset(Dp::new(card.x.get()), Dp::new(card.y.get()))
                            .opacity(card.opacity.get())
                            .backdrop(effect, 12.dp());
                        ui.spacer(Dp::new(card.width.get()), 40.dp(), glass);
                    }
                });
            });
        }))
    }
}

fn framed(view: &mut View) -> TestResult<SceneSnapshot> {
    let mut builder = SceneBuilder::default();
    let viewport = Viewport::new(SIZE, Density::ONE);
    (frame_into(view, viewport, &mut NoText, &mut builder)).without_failures()?;
    Ok(builder.snapshot())
}

fn presented_cells(blurs: &mut BackdropBlurs, view: &mut View) -> TestResult<Option<Vec<Rect>>> {
    let scene = framed(view)?;
    let state = SurfaceState::default();
    let frame = blurs.blur_frame(layer()?, &state, scene.at(Duration::ZERO), SIZE);
    let cells = blur_cells(&frame.state);
    blurs.mark_shown(frame);
    Ok(cells)
}

fn blur_cells(state: &SurfaceState) -> Option<Vec<Rect>> {
    let Some(SurfaceChange::BlurRegion(cells)) = state.get(SurfaceField::BlurRegion) else {
        return None;
    };
    cells.clone()
}

fn blurs_of_layer(window_outline: Option<PathData>) -> TestResult<BackdropBlurs> {
    let mut blurs = BackdropBlurs::default();
    blurs.blur_within(layer()?, window_outline);
    Ok(blurs)
}

fn covers(cells: &[Rect], (x, y): (f64, f64)) -> bool {
    (cells.iter()).any(|cell| {
        let (left, top) = (cell.x.get(), cell.y.get());
        let (right, bottom) = ((cell.x + cell.width).get(), (cell.y + cell.height).get());
        left < x && x < right && top < y && y < bottom
    })
}

fn moved(cells: &[Rect], (x, y): (f64, f64)) -> Vec<Rect> {
    (cells.iter())
        .map(|cell| cell.translated(lavashell_core::geometry::Point::new(Dp::new(x), Dp::new(y))))
        .collect()
}

fn cells_of(found: Option<Vec<Rect>>) -> TestResult<Vec<Rect>> {
    found.ok_or(TestError::Missing("the blur region of the layer"))
}

#[test]
fn a_floating_card_on_a_transparent_layer_blurs_only_its_rounded_cells() -> TestResult {
    let card = Card::new();
    let mut view = card.compose(None)?;
    let cells = cells_of(presented_cells(&mut blurs_of_layer(None)?, &mut view)?)?;
    assert!(covers(&cells, (60.0, 30.0)));
    assert!(covers(&cells, (21.5, 30.0)));
    for empty in [(10.0, 30.0), (60.0, 60.0), (150.0, 30.0), (190.0, 110.0)] {
        assert!(!covers(&cells, empty), "{empty:?}");
    }
    assert!(!covers(&cells, (20.5, 10.5)), "the rounded corner");
    assert!(cells.len() > 1);
    Ok(())
}

#[test]
fn moving_resizing_hiding_and_unmounting_a_card_changes_the_blur_region() -> TestResult {
    let card = Card::new();
    let mut view = card.compose(None)?;
    let mut blurs = blurs_of_layer(None)?;
    let first = cells_of(presented_cells(&mut blurs, &mut view)?)?;
    card.x.set(50.0);
    card.y.set(30.0);
    let shifted = cells_of(presented_cells(&mut blurs, &mut view)?)?;
    assert_eq!(shifted, moved(&first, (30.0, 20.0)));
    card.width.set(120.0);
    let widened = cells_of(presented_cells(&mut blurs, &mut view)?)?;
    assert!(covers(&widened, (160.0, 50.0)) && !covers(&shifted, (160.0, 50.0)));
    card.opacity.set(0.0);
    assert_eq!(presented_cells(&mut blurs, &mut view)?, Some(Vec::new()));
    card.opacity.set(1.0);
    assert_eq!(presented_cells(&mut blurs, &mut view)?, Some(widened));
    card.mounted.set(false);
    assert_eq!(presented_cells(&mut blurs, &mut view)?, Some(Vec::new()));
    Ok(())
}

#[test]
fn a_card_scrolled_partly_out_of_its_clip_blurs_only_the_part_inside() -> TestResult {
    let card = Card::new();
    card.y.set(-25.0);
    let mut view = card.compose(Some(60.dp()))?;
    let cells = cells_of(presented_cells(&mut blurs_of_layer(None)?, &mut view)?)?;
    let top = (cells.iter())
        .map(|cell| cell.y.get())
        .fold(f64::INFINITY, f64::min);
    assert!((top - 0.0).abs() < f64::EPSILON, "top {top}");
    assert!(
        covers(&cells, (21.0, 0.5)),
        "the corner above the clip is cut off"
    );
    let bottom = (cells.iter())
        .map(|cell| (cell.y + cell.height).get())
        .fold(0.0, f64::max);
    assert!((bottom - 15.0).abs() < f64::EPSILON, "bottom {bottom}");
    Ok(())
}

#[test]
fn steady_frames_present_the_same_blur_region() -> TestResult {
    let card = Card::new();
    let mut view = card.compose(None)?;
    let mut blurs = blurs_of_layer(None)?;
    let first = presented_cells(&mut blurs, &mut view)?;
    view.invalidate();
    assert_eq!(presented_cells(&mut blurs, &mut view)?, first);
    Ok(())
}

#[test]
fn a_state_commit_keeps_the_last_presented_cells_until_the_surface_is_forgotten() -> TestResult {
    let card = Card::new();
    let mut view = card.compose(None)?;
    let mut blurs = blurs_of_layer(None)?;
    let layer = layer()?;
    let state = SurfaceState::default();
    assert_eq!(*blurs.committed_state(layer, &state), state);
    let presented = presented_cells(&mut blurs, &mut view)?;
    assert_eq!(blur_cells(&blurs.committed_state(layer, &state)), presented);
    blurs.blur_within(layer, None);
    assert_eq!(blur_cells(&blurs.committed_state(layer, &state)), presented);
    blurs.forget(layer);
    assert_eq!(*blurs.committed_state(layer, &state), state);
    Ok(())
}

#[test]
fn a_surface_without_backdrop_blur_presents_its_state_unchanged() -> TestResult {
    let card = Card::new();
    let scene = framed(&mut card.compose(None)?)?;
    let mut state = SurfaceState::default();
    state.apply(SurfaceChange::BlurRegion(Some(vec![Rect::from_size(SIZE)])));
    let blurs = BackdropBlurs::default();
    let frame = blurs.blur_frame(layer()?, &state, scene.at(Duration::ZERO), SIZE);
    assert!(matches!(frame.state, Cow::Borrowed(borrowed) if *borrowed == state));
    Ok(())
}

#[test]
fn cards_reaching_past_the_window_outline_are_cut_at_it() -> TestResult {
    let card = Card::new();
    let mut view = card.compose(None)?;
    let outline =
        lavashell_core::surface::SurfaceOutline::Rounded(lavashell_core::shape::RoundedRect::new(
            Rect::new(0.dp(), 0.dp(), 60.dp(), 120.dp()),
            lavashell_core::shape::Corners::default(),
        ));
    let within = lavashell_renderer::outline_path(&outline)?;
    let cells = cells_of(presented_cells(
        &mut blurs_of_layer(Some(within))?,
        &mut view,
    )?)?;
    assert!(covers(&cells, (40.0, 30.0)));
    assert!(!covers(&cells, (61.0, 30.0)));
    Ok(())
}

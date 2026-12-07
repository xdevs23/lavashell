// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, fill, leaf, rect, tree};
use crate::outline_path;
use crate::paint::SurfaceFrame;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::SceneTree;
use lavashell_core::shape::Polygon;
use lavashell_core::surface::{SurfaceId, SurfaceOutline};
use lavashell_draw::{ClipOutline, FlatSegment, PathData};
use lavashell_test_fixtures::issued_surface_id;
use std::sync::{Arc, Weak};
use std::time::Duration;

fn outline(min: f64, max: f64) -> Result<Arc<PathData>, TestError> {
    let corner = |x: f64, y: f64| Point::new(Dp::new(x), Dp::new(y));
    let square = Polygon::new([
        corner(min, min),
        corner(max, min),
        corner(max, max),
        corner(min, max),
    ])?;
    Ok(Arc::new(outline_path(&SurfaceOutline::Contours(vec![
        square,
    ]))?))
}

fn card() -> Result<SceneTree, TestError> {
    tree([leaf(
        1,
        None,
        vec![fill(rect(0.0, 0.0, 40.0, 30.0), Color::WHITE)],
    )?])
}

fn paint_outlined(
    screen: &mut Screen,
    card: &SceneTree,
    surface: SurfaceId,
    outline: &Arc<PathData>,
) -> Result<Arc<[FlatSegment]>, TestError> {
    let snapshot = card.snapshot();
    let frame = SurfaceFrame {
        surface,
        tree: snapshot.at(Duration::ZERO),
        extent: screen.target.extent(),
        dp_to_output: screen.dp_to_output,
        damage: Some(Rect::from_size(screen.size())),
        clear: Color::TRANSPARENT,
        outline: Some(outline),
        scene: None,
        streams: &screen.streams,
        sequence: 1,
    };
    screen.painter.paint_surface(frame, &mut screen.plan)?;
    let shapes = screen.plan.shapes();
    (screen.plan.ops().iter())
        .flat_map(|op| [op.clip(), op.placement().clip()].into_iter().flatten())
        .flat_map(|clip| shapes.outline_clips(clip))
        .find_map(|clipped| match clipped.outline() {
            ClipOutline::Path(path) => Some(Arc::clone(path.shared_segments())),
            ClipOutline::RoundedRect(_) | ClipOutline::Field(_) => None,
        })
        .ok_or(TestError::Missing("a planned outline path clip"))
}

#[test]
fn painting_another_surface_keeps_the_flattened_paths_of_the_first() -> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    let card = card()?;
    let (panel, window) = (issued_surface_id(7)?, issued_surface_id(8)?);
    let (panel_outline, window_outline) = (outline(2.0, 28.0)?, outline(4.0, 26.0)?);
    let first = paint_outlined(&mut screen, &card, panel, &panel_outline)?;
    let between = paint_outlined(&mut screen, &card, window, &window_outline)?;
    let again = paint_outlined(&mut screen, &card, panel, &panel_outline)?;
    assert!(!Arc::ptr_eq(&first, &between));
    assert!(Arc::ptr_eq(&first, &again));
    Ok(())
}

#[test]
fn forgetting_a_surface_releases_only_its_flattened_paths() -> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    let card = card()?;
    let (panel, window) = (issued_surface_id(7)?, issued_surface_id(8)?);
    let (panel_outline, window_outline) = (outline(2.0, 28.0)?, outline(4.0, 26.0)?);
    let panel_segments: Weak<[FlatSegment]> =
        Arc::downgrade(&paint_outlined(&mut screen, &card, panel, &panel_outline)?);
    let window_segments = paint_outlined(&mut screen, &card, window, &window_outline)?;
    assert!(panel_segments.upgrade().is_some());
    assert_eq!(Arc::strong_count(&panel_outline), 2);
    screen.painter.forget_surface(panel);
    assert!(panel_segments.upgrade().is_none());
    assert_eq!(Arc::strong_count(&panel_outline), 1);
    let window_again = paint_outlined(&mut screen, &card, window, &window_outline)?;
    assert!(Arc::ptr_eq(&window_segments, &window_again));
    Ok(())
}

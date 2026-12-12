// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::accessibility::Role;
use crate::animation::{Animation, Easing, Keyframe, Keyframes, Playback, Repeat, Tween};
use crate::geometry::{Axis, Color, Viewport};
use crate::scene::Brush;
use crate::scroll::ScrollState;
use crate::units::{Radians, RadiansExt};
use std::time::Duration;

fn painted_colors(scene: &Scene) -> Vec<Color> {
    scene
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            DrawCommand::Fill {
                brush: Brush::Solid(color),
                ..
            } => Some(color),
            _ => None,
        })
        .collect()
}

#[test]
fn offscreen_child_rotated_into_view_by_static_parent_is_not_culled() -> TestResult {
    let target_color = Color::rgb(0x0012_3456);
    let build = |angle: Radians| {
        let scroll = ScrollState::new(Axis::Vertical);
        View::new(crate::platform::fixture::facts(), move |ui| {
            ui.scroll(
                scroll.clone(),
                Modifier::new().size(100.dp(), 100.dp()),
                move |ui| {
                    ui.layout(
                        Axis::Horizontal,
                        Modifier::new().size(100.dp(), 400.dp()).rotation(angle),
                        |ui| {
                            ui.spacer(
                                40.dp(),
                                40.dp(),
                                Modifier::new()
                                    .offset(30.dp(), 330.dp())
                                    .tag("target")
                                    .background(target_color),
                            );
                        },
                    );
                    ui.spacer(100.dp(), 600.dp(), Modifier::new());
                },
            );
        })
    };
    let mut unrotated_scene = Scene::default();
    let mut unrotated = build(Radians::ZERO);
    advance(&mut unrotated_scene, &mut unrotated, WINDOW_SIZE, 0)?;
    assert!(
        !painted_colors(&unrotated_scene).contains(&target_color),
        "unrotated child at y=[330, 370] must be culled outside the [0, 100] viewport"
    );

    let mut rotated_scene = Scene::default();
    let mut rotated = build(180.deg());
    advance(&mut rotated_scene, &mut rotated, WINDOW_SIZE, 0)?;
    assert!(
        painted_colors(&rotated_scene).contains(&target_color),
        "child rotated 180 deg into [30, 70] x [30, 70] must not be culled"
    );
    let shown = rotated.tagged_bounds(&"target")?;
    assert_rect_near(shown, Rect::new(30.dp(), 30.dp(), 40.dp(), 40.dp()));
    assert!(
        shown
            .intersection(Rect::new(0.dp(), 0.dp(), 100.dp(), 100.dp()))
            .is_some()
    );
    Ok(())
}

#[test]
fn offscreen_child_of_animated_rotation_is_not_culled_while_spinning_and_culls_after_tau()
-> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let spin = Animation::new(Radians::ZERO)?;
    let spinning = spin.clone();
    let marker_color = Color::rgb(0x0065_4321);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let spinning = spinning.clone();
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .animated_rotation(spinning.clone()),
                    |ui| {
                        ui.spacer(40.dp(), 40.dp(), Modifier::new().background(marker_color));
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(
        !painted_colors(&scene).contains(&marker_color),
        "unrotated offscreen item starts culled"
    );

    let frames = Keyframes::new([
        Keyframe::new(Duration::ZERO, Radians::ZERO).easing(Easing::Linear),
        Keyframe::new(Duration::from_millis(400), Radians::TAU),
    ])?;
    spin.play(
        frames,
        Playback {
            repeat: Repeat::Once,
            ..Playback::default()
        },
    );
    advance(&mut scene, &mut view, WINDOW_SIZE, 100)?;
    assert!(
        painted_colors(&scene).contains(&marker_color),
        "spinning node and its child must not be culled"
    );

    advance(&mut scene, &mut view, WINDOW_SIZE, 500)?;
    assert!(
        !painted_colors(&scene).contains(&marker_color),
        "settled TAU rotation must resume normal offscreen culling"
    );
    Ok(())
}

pub(in crate::view) fn assert_rect_near(actual: Rect, expected: Rect) {
    let tol = Dp::new(1e-9);
    assert!(
        (actual.x - expected.x).abs() <= tol
            && (actual.y - expected.y).abs() <= tol
            && (actual.width - expected.width).abs() <= tol
            && (actual.height - expected.height).abs() <= tol,
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn static_rotation_transforms_pointer_hits_and_accessibility_bounds() -> TestResult {
    let hits = State::new(0_u32);
    let activated = hits.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let activated = activated.clone();
        ui.spacer(
            100.dp(),
            20.dp(),
            Modifier::new()
                .offset(50.dp(), 50.dp())
                .rotation(90.deg())
                .tag("rotated-bar")
                .semantics_with(|s| s.role = Some(Role::Button))
                .on_activate(move |_| activated.update(|n| *n += 1)),
        );
    });
    advance_with(
        &mut scene,
        &mut view,
        Viewport::new(Size::new(200.dp(), 200.dp()), Density::ONE),
        &mut Metrics,
    )?;
    let rotated_aabb = Rect::new(90.dp(), 10.dp(), 20.dp(), 100.dp());
    assert_rect_near(view.tagged_bounds(&"rotated-bar")?, rotated_aabb);
    let accessible = view
        .accessibility()
        .nodes
        .values()
        .find(|node| node.role == Role::Button)
        .required("rotated button accessible node")?;
    assert_rect_near(accessible.bounds, rotated_aabb);

    press_and_release_at(&mut view, Point::new(60.dp(), 60.dp()));
    assert_eq!(hits.get(), 0);
    press_and_release_at(&mut view, Point::new(100.dp(), 20.dp()));
    assert_eq!(hits.get(), 1);
    press_and_release_at(&mut view, Point::new(100.dp(), 100.dp()));
    assert_eq!(hits.get(), 2);
    Ok(())
}

#[test]
fn static_rotation_on_parent_transforms_child_hits_and_accessibility_bounds() -> TestResult {
    let hits = State::new(0_u32);
    let activated = hits.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let activated = activated.clone();
        ui.layout(
            Axis::Horizontal,
            Modifier::new()
                .offset(50.dp(), 50.dp())
                .size(100.dp(), 20.dp())
                .rotation(90.deg()),
            move |ui| {
                let activated = activated.clone();
                ui.spacer(
                    100.dp(),
                    20.dp(),
                    Modifier::new()
                        .tag("rotated-child")
                        .semantics_with(|s| s.role = Some(Role::Button))
                        .on_activate(move |_| activated.update(|n| *n += 1)),
                );
            },
        );
    });
    advance_with(
        &mut scene,
        &mut view,
        Viewport::new(Size::new(200.dp(), 200.dp()), Density::ONE),
        &mut Metrics,
    )?;
    let rotated_aabb = Rect::new(90.dp(), 10.dp(), 20.dp(), 100.dp());
    assert_rect_near(view.tagged_bounds(&"rotated-child")?, rotated_aabb);
    let accessible = view
        .accessibility()
        .nodes
        .values()
        .find(|node| node.role == Role::Button)
        .required("child button accessible node")?;
    assert_rect_near(accessible.bounds, rotated_aabb);

    press_and_release_at(&mut view, Point::new(60.dp(), 60.dp()));
    assert_eq!(hits.get(), 0);
    press_and_release_at(&mut view, Point::new(100.dp(), 20.dp()));
    assert_eq!(hits.get(), 1);
    Ok(())
}

#[test]
fn animated_rotation_updates_pointer_hits_and_bounds_as_presentation_advances() -> TestResult {
    let angle = Animation::new(Radians::ZERO)?;
    let rotating = angle.clone();
    let hits = State::new(0_u32);
    let activated = hits.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let activated = activated.clone();
        ui.spacer(
            100.dp(),
            20.dp(),
            Modifier::new()
                .offset(50.dp(), 50.dp())
                .animated_rotation(rotating.clone())
                .tag("animated-bar")
                .on_activate(move |_| activated.update(|n| *n += 1)),
        );
    });
    advance(&mut scene, &mut view, Size::new(200.dp(), 200.dp()), 0)?;
    let tween = Tween::new(Duration::from_millis(1000))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    angle.animate_to(180.deg(), tween)?;
    advance(&mut scene, &mut view, Size::new(200.dp(), 200.dp()), 0)?;

    press_and_release_at(&mut view, Point::new(60.dp(), 60.dp()));
    assert_eq!(hits.get(), 1);

    view.record_presentation(Duration::from_millis(500));
    let rotated_aabb = Rect::new(90.dp(), 10.dp(), 20.dp(), 100.dp());
    assert_rect_near(view.tagged_bounds(&"animated-bar")?, rotated_aabb);
    press_and_release_at(&mut view, Point::new(60.dp(), 60.dp()));
    assert_eq!(hits.get(), 1);
    press_and_release_at(&mut view, Point::new(100.dp(), 20.dp()));
    assert_eq!(hits.get(), 2);
    Ok(())
}

#[test]
fn rotated_text_accessibility_runs_match_rotated_node_bounds() -> TestResult {
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        ui.text(
            "abcd",
            Modifier::new().offset(50.dp(), 50.dp()).rotation(90.deg()),
        );
    });
    view.set_accessibility_text_geometry(true);
    advance_with(
        &mut scene,
        &mut view,
        Viewport::new(Size::new(200.dp(), 200.dp()), Density::ONE),
        &mut super::selection::Shaped,
    )?;
    let accessible = view
        .accessibility()
        .nodes
        .values()
        .find(|node| node.role == Role::Text)
        .required("rotated text accessible node")?;
    let expected_bounds = Rect::new(60.dp(), 40.dp(), 20.dp(), 40.dp());
    assert_rect_near(accessible.bounds, expected_bounds);
    let text = accessible
        .text
        .as_ref()
        .required("rotated accessible text")?;
    assert_eq!(text.runs.len(), 1);
    let chars = &text.runs[0].character_bounds;
    assert_eq!(chars.len(), 4);
    for (index, actual) in chars.iter().enumerate() {
        let expected = Rect::new(
            60.dp(),
            40.dp() + repeated(10.dp(), index),
            20.dp(),
            10.dp(),
        );
        assert_rect_near(*actual, expected);
    }
    Ok(())
}

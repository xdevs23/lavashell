// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Animation, Easing, Keyframe, Keyframes, Playback, Repeat, Tween};
use crate::geometry::{Axis, Color};
use crate::scene::Brush;
use crate::scroll::ScrollState;
use crate::units::{Radians, RadiansExt};
use std::cell::Cell;
use std::rc::Rc;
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
fn an_offscreen_clipped_container_with_a_canvas_is_culled_until_scrolled_into_view() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let counted = Rc::clone(&draws);
    let ink = Color::rgb(0x00aa_bbcc);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let counted = Rc::clone(&counted);
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                let counted = Rc::clone(&counted);
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::all(8.dp())),
                    move |ui| {
                        let counted = Rc::clone(&counted);
                        ui.canvas(Size::new(100.dp(), 40.dp()), Modifier::new(), move |d| {
                            counted.set(counted.get() + 1);
                            d.fill(Rect::from_size(Size::new(100.dp(), 40.dp())), ink);
                        });
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(draws.get(), 0);
    assert!(!painted_colors(&scene).contains(&ink));

    scroll.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(draws.get(), 1);
    assert!(painted_colors(&scene).contains(&ink));
    Ok(())
}

#[test]
fn an_offscreen_clipped_canvas_is_culled_until_scrolled_into_view() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let counted = Rc::clone(&draws);
    let ink = Color::rgb(0x0011_2233);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let counted = Rc::clone(&counted);
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                let counted = Rc::clone(&counted);
                ui.canvas(
                    Size::new(100.dp(), 40.dp()),
                    Modifier::new().clip(Corners::all(6.dp())),
                    move |d| {
                        counted.set(counted.get() + 1);
                        d.fill(Rect::from_size(Size::new(100.dp(), 40.dp())), ink);
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(draws.get(), 0);

    scroll.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(draws.get(), 1);
    assert!(painted_colors(&scene).contains(&ink));
    Ok(())
}

#[test]
fn an_offscreen_clipped_container_with_a_rotating_child_is_culled_until_scrolled_into_view()
-> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let spin = Animation::new(Radians::ZERO)?;
    let spinning = spin.clone();
    let marker = Color::rgb(0x00cc_5500);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let spinning = spinning.clone();
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                let spinning = spinning.clone();
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::all(8.dp())),
                    move |ui| {
                        ui.layout(
                            Axis::Horizontal,
                            Modifier::new()
                                .size(40.dp(), 40.dp())
                                .animated_rotation(spinning.clone()),
                            |ui| {
                                ui.spacer(24.dp(), 24.dp(), Modifier::new().background(marker));
                            },
                        );
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    let frames = Keyframes::new([
        Keyframe::new(Duration::ZERO, Radians::ZERO).easing(Easing::Linear),
        Keyframe::new(Duration::from_millis(400), Radians::TAU),
    ])?;
    spin.play(
        frames,
        Playback {
            repeat: Repeat::Forever,
            ..Playback::default()
        },
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 100)?;
    assert!(!painted_colors(&scene).contains(&marker));

    scroll.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 150)?;
    assert!(painted_colors(&scene).contains(&marker));
    Ok(())
}

#[test]
fn an_unclipped_rotated_leaf_culls_far_offscreen_and_paints_when_its_rotated_corner_overlaps()
-> TestResult {
    let far_color = Color::rgb(0x0010_2030);
    let near_color = Color::rgb(0x0040_5060);
    let spin = Animation::new(Radians::ZERO)?;
    let spinning = spin.clone();
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let spinning = spinning.clone();
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 210.dp(), Modifier::new());
                ui.spacer(
                    100.dp(),
                    100.dp(),
                    Modifier::new().rotation(45.deg()).background(near_color),
                );
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
                ui.spacer(
                    100.dp(),
                    100.dp(),
                    Modifier::new()
                        .animated_rotation(spinning.clone())
                        .background(far_color),
                );
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
            },
        );
    });
    let frames = Keyframes::new([
        Keyframe::new(Duration::ZERO, Radians::ZERO).easing(Easing::Linear),
        Keyframe::new(Duration::from_millis(400), Radians::TAU),
    ])?;
    spin.play(
        frames,
        Playback {
            repeat: Repeat::Forever,
            ..Playback::default()
        },
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 100)?;
    let colors = painted_colors(&scene);
    assert!(colors.contains(&near_color));
    assert!(!colors.contains(&far_color));

    scroll.jump_to(500.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 150)?;
    assert!(painted_colors(&scene).contains(&far_color));
    Ok(())
}

#[test]
fn a_clipped_container_with_a_modal_or_shared_descendant_is_not_culled() -> TestResult {
    let modal_color = Color::rgb(0x00aa_0001);
    let shared_color = Color::rgb(0x00aa_0003);
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::default()),
                    |ui| {
                        ui.spacer(
                            40.dp(),
                            40.dp(),
                            Modifier::new().modal().background(modal_color),
                        );
                    },
                );
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::default()),
                    |ui| {
                        ui.shared(
                            "clipped-shared",
                            Modifier::new().transition(
                                Tween::new(Duration::from_millis(200)).easing(Easing::Linear),
                            ),
                            |ui| {
                                ui.spacer(
                                    40.dp(),
                                    40.dp(),
                                    Modifier::new().background(shared_color),
                                );
                            },
                        );
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let colors = painted_colors(&scene);
    assert!(colors.contains(&modal_color));
    assert!(colors.contains(&shared_color));
    Ok(())
}

#[test]
fn a_clipped_container_with_a_focused_descendant_is_not_culled() -> TestResult {
    let focused_color = Color::rgb(0x00aa_0002);
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                ui.layout(
                    Axis::Vertical,
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::default()),
                    |ui| {
                        ui.spacer(
                            40.dp(),
                            40.dp(),
                            Modifier::new()
                                .tag("offscreen-focus")
                                .focusable(true)
                                .on_activate(|_| {})
                                .background(focused_color),
                        );
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(!painted_colors(&scene).contains(&focused_color));

    scroll.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    view.focus_requests().focus("offscreen-focus");
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 32)?;
    scroll.jump_to(Dp::ZERO);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 48)?;
    assert!(painted_colors(&scene).contains(&focused_color));
    Ok(())
}

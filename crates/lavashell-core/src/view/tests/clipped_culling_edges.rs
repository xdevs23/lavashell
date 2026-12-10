// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::accessibility::Role;
use crate::animation::Animation;
use crate::effects::Shadow;
use crate::geometry::{Axis, Color};
use crate::scene::Brush;
use crate::scroll::ScrollState;
use crate::units::RadiansExt;
use std::cell::Cell;
use std::rc::Rc;

const REACHING_UP: Shadow = crate::constant!(Shadow::new(
    Color::rgb(0),
    Dp::ZERO,
    Point::new(Dp::ZERO, Dp::new(-60.0))
));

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
fn a_double_rotated_leaf_paints_when_nested_rotations_reach_into_the_culling_window() -> TestResult
{
    let overlapping = Color::rgb(0x0022_8844);
    let far = Color::rgb(0x0088_2244);
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            |ui| {
                ui.spacer(100.dp(), 260.dp(), Modifier::new());
                ui.spacer(
                    100.dp(),
                    40.dp(),
                    Modifier::new()
                        .rotation(180.deg())
                        .offset(Dp::ZERO, 120.dp())
                        .rotation(45.deg())
                        .background(overlapping),
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                ui.spacer(
                    40.dp(),
                    40.dp(),
                    Modifier::new()
                        .rotation(45.deg())
                        .rotation(45.deg())
                        .background(far),
                );
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let colors = painted_colors(&scene);
    assert!(colors.contains(&overlapping));
    assert!(!colors.contains(&far));
    Ok(())
}

#[test]
fn cancelling_animated_offsets_around_a_rotation_do_not_cull_a_leaf_rotated_into_view() -> TestResult
{
    let ink = Color::rgb(0x0055_7799);
    let up = Animation::new(Point::new(Dp::ZERO, -150.dp()))?;
    let down = Animation::new(Point::new(Dp::ZERO, 150.dp()))?;
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (up, down) = (up.clone(), down.clone());
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 300.dp(), Modifier::new());
                ui.spacer(
                    40.dp(),
                    40.dp(),
                    Modifier::new()
                        .animated_offset(up.clone())
                        .rotation(180.deg())
                        .animated_offset(down.clone())
                        .background(ink),
                );
                ui.spacer(100.dp(), 300.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(painted_colors(&scene).contains(&ink));
    Ok(())
}

#[test]
fn an_offscreen_clip_rect_container_culls_its_canvas_and_clamps_oversized_bounds() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let counted = Rc::clone(&draws);
    let ink = Color::rgb(0x0033_6699);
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
                        .clip_rect(Rect::new(Dp::ZERO, Dp::ZERO, 200.dp(), 200.dp()), Dp::ZERO),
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

    scroll.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(draws.get(), 1);
    assert!(painted_colors(&scene).contains(&ink));
    Ok(())
}

#[test]
fn shadow_and_outline_before_clip_prevent_culling_while_after_clip_stay_culled() -> TestResult {
    let before_shadow = Color::rgb(0x00aa_1101);
    let after_shadow = Color::rgb(0x00aa_1102);
    let before_outline = Color::rgb(0x00aa_1103);
    let after_outline = Color::rgb(0x00aa_1104);
    let build = |modifier: Modifier| {
        let scroll = ScrollState::new(Axis::Vertical);
        View::new(crate::platform::fixture::facts(), move |ui| {
            let modifier = modifier.clone();
            ui.scroll(
                scroll.clone(),
                Modifier::new().size(100.dp(), 100.dp()),
                move |ui| {
                    ui.spacer(100.dp(), 220.dp(), Modifier::new());
                    ui.spacer(100.dp(), 40.dp(), modifier.clone());
                    ui.spacer(100.dp(), 400.dp(), Modifier::new());
                },
            );
        })
    };

    let mut scene = Scene::default();
    let mut view = build(
        Modifier::new()
            .shadow(REACHING_UP, Dp::ZERO)
            .clip(Corners::default())
            .background(before_shadow),
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(painted_colors(&scene).contains(&before_shadow));

    let mut scene = Scene::default();
    let mut view = build(
        Modifier::new()
            .clip(Corners::default())
            .shadow(REACHING_UP, Dp::ZERO)
            .background(after_shadow),
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(!painted_colors(&scene).contains(&after_shadow));

    let mut scene = Scene::default();
    let mut view = build(
        Modifier::new()
            .outline(before_outline, 30.dp(), Dp::ZERO, 10.dp())
            .clip(Corners::default())
            .background(before_outline),
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(painted_colors(&scene).contains(&before_outline));

    let mut scene = Scene::default();
    let mut view = build(
        Modifier::new()
            .clip(Corners::default())
            .outline(after_outline, 30.dp(), Dp::ZERO, 10.dp())
            .background(after_outline),
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(!painted_colors(&scene).contains(&after_outline));
    Ok(())
}

#[test]
fn offscreen_clipped_descendants_keep_clipped_accessible_visible_bounds() -> TestResult {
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
                        ui.layout(
                            Axis::Vertical,
                            Modifier::new().size(100.dp(), 40.dp()).clip_rect(
                                Rect::new(Dp::ZERO, Dp::ZERO, 50.dp(), 40.dp()),
                                Dp::ZERO,
                            ),
                            |ui| {
                                ui.spacer(
                                    20.dp(),
                                    20.dp(),
                                    Modifier::new()
                                        .position(Point::new(10.dp(), 10.dp()))
                                        .tag("positioned-in-clip")
                                        .semantics_with(|s| {
                                            s.role = Some(Role::ListItem);
                                            s.name = Some(String::from("Clipped item"));
                                        }),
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
    let index = view
        .index_tagged(&"positioned-in-clip")
        .required("positioned item inside offscreen clip")?;
    let accessible = view
        .accessibility()
        .nodes
        .get(&view.nodes[index].id)
        .required("accessible node for clipped item")?;
    assert_eq!(accessible.visible_bounds, None);
    Ok(())
}

#[test]
fn a_nested_scroll_inside_a_culled_subtree_culls_its_canvas_until_scrolled_into_view() -> TestResult
{
    let outer = ScrollState::new(Axis::Vertical);
    let inner = ScrollState::new(Axis::Horizontal);
    let outer_list = outer.clone();
    let inner_list = inner.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let counted = Rc::clone(&draws);
    let ink = Color::rgb(0x0077_44cc);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let counted = Rc::clone(&counted);
        let inner_list = inner_list.clone();
        ui.scroll(
            outer_list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
                let counted = Rc::clone(&counted);
                ui.scroll(
                    inner_list.clone(),
                    Modifier::new().size(100.dp(), 40.dp()),
                    move |ui| {
                        let counted = Rc::clone(&counted);
                        ui.canvas(Size::new(200.dp(), 40.dp()), Modifier::new(), move |d| {
                            counted.set(counted.get() + 1);
                            d.fill(Rect::from_size(Size::new(200.dp(), 40.dp())), ink);
                        });
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(draws.get(), 0);

    outer.jump_to(400.dp());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(draws.get(), 1);
    assert!(painted_colors(&scene).contains(&ink));
    Ok(())
}

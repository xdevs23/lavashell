// SPDX-License-Identifier: GPL-3.0-only
use super::{Measure, WINDOW, activate_at, at_ms, fill_rects};
use crate::animation::{Animation, Easing, Tween};
use crate::geometry::{Axis, Color, Point, Rect, Size};
use crate::reactive::State;
use crate::scroll::ScrollState;
use crate::shape::Corners;
use crate::test_error::TestResult;
use crate::ui::{Arrangement, Modifier, Ui};
use crate::units::{Dp, DpExt};
use crate::view::View;
use crate::view::test_scene::{Scene, advance_with, advance_with_timing};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn solid_colors(scene: &Scene) -> Vec<Color> {
    fill_rects(scene)
        .into_iter()
        .map(|(_, color)| color)
        .collect()
}

#[test]
fn culled_child_slot_and_canvas_appear_when_scrolled_into_view_while_parent_reuses() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let child_ink = Color::rgb(0x0011_aa88);
    let canvas_ink = Color::rgb(0x00cc_4422);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let list = list.clone();
        ui.scroll(list, Modifier::new().size(120.dp(), 100.dp()), move |ui| {
            ui.scoped(
                "outer",
                Modifier::new().size(120.dp(), 700.dp()),
                move |ui| {
                    ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                        ui.scoped(
                            "inner",
                            Modifier::new().size(120.dp(), 700.dp()),
                            move |ui| {
                                ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                                    ui.spacer(120.dp(), 200.dp(), Modifier::new());
                                    ui.spacer(120.dp(), 200.dp(), Modifier::new());
                                    ui.scoped(
                                        "deep_card",
                                        Modifier::new()
                                            .size(120.dp(), 40.dp())
                                            .clip(Corners::default())
                                            .background(child_ink),
                                        move |ui| {
                                            ui.canvas(
                                                Size::new(60.dp(), 20.dp()),
                                                Modifier::new(),
                                                move |d| {
                                                    d.fill(d.bounds, canvas_ink);
                                                },
                                            );
                                        },
                                    );
                                    ui.spacer(120.dp(), 260.dp(), Modifier::new());
                                });
                            },
                        );
                    });
                },
            );
        });
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert!(!solid_colors(&scene).contains(&child_ink));
    assert!(!solid_colors(&scene).contains(&canvas_ink));

    let before = view.stats();
    scroll.jump_to(400.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    let after = view.stats();
    assert!(after.reused_components > before.reused_components);
    let colors = solid_colors(&scene);
    assert!(colors.contains(&child_ink));
    assert!(colors.contains(&canvas_ink));
    Ok(())
}

#[test]
fn inline_component_with_child_slots_survives_sink_restart() -> TestResult {
    let inlined = State::new(false);
    let read_inlined = inlined.clone();
    let leaf_ink = Color::rgb(0x0044_aa66);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let with_transition = read_inlined.get();
        ui.scoped(
            "parent",
            Modifier::new().size(160.dp(), 100.dp()),
            move |ui| {
                let middle_modifier = if with_transition {
                    Modifier::new()
                        .size(120.dp(), 60.dp())
                        .transition(Tween::new(Duration::from_millis(200)).easing(Easing::Linear))
                } else {
                    Modifier::new().size(120.dp(), 60.dp())
                };
                ui.scoped("middle", middle_modifier, move |ui| {
                    ui.scoped(
                        "grandchild",
                        Modifier::new().size(80.dp(), 40.dp()),
                        move |ui| {
                            ui.spacer(80.dp(), 40.dp(), Modifier::new().background(leaf_ink));
                        },
                    );
                });
            },
        );
    });

    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(0))?;
    assert!(solid_colors(&scene).contains(&leaf_ink));

    inlined.set(true);
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(16))?;
    assert!(solid_colors(&scene).contains(&leaf_ink));

    let mut restarted = Scene::default();
    advance_with_timing(&mut restarted, &mut view, WINDOW, &mut Measure, at_ms(32))?;
    assert!(solid_colors(&restarted).contains(&leaf_ink));
    Ok(())
}

#[test]
fn overlay_above_stacking_order_matches_inline_order_across_child_slots() -> TestResult {
    let moved = State::new(false);
    let read_moved = moved.clone();
    let first_overlay = Color::rgb(0x00ee_3344);
    let second_overlay = Color::rgb(0x0033_66ee);
    let tween = Tween::new(Duration::from_millis(400)).easing(Easing::Linear);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let arrived = read_moved.get();
        ui.layout(Axis::Horizontal, Modifier::new(), move |ui| {
            ui.layout(
                Axis::Vertical,
                Modifier::new().size(60.dp(), 120.dp()),
                move |ui| {
                    if !arrived {
                        ui.shared("first", Modifier::new().transition(tween), |ui| {
                            ui.spacer(30.dp(), 30.dp(), Modifier::new().background(first_overlay));
                        });
                        ui.shared("second", Modifier::new().transition(tween), |ui| {
                            ui.spacer(30.dp(), 30.dp(), Modifier::new().background(second_overlay));
                        });
                    }
                },
            );
            ui.scoped(
                "parent",
                Modifier::new().size(120.dp(), 120.dp()),
                move |ui| {
                    ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                        ui.scoped(
                            "slot_child",
                            Modifier::new().size(60.dp(), 40.dp()),
                            move |ui| {
                                if arrived {
                                    ui.shared("first", Modifier::new().transition(tween), |ui| {
                                        ui.spacer(
                                            30.dp(),
                                            30.dp(),
                                            Modifier::new().background(first_overlay),
                                        );
                                    });
                                }
                            },
                        );
                        if arrived {
                            ui.shared("second", Modifier::new().transition(tween), |ui| {
                                ui.spacer(
                                    30.dp(),
                                    30.dp(),
                                    Modifier::new().background(second_overlay),
                                );
                            });
                        }
                    });
                },
            );
        });
    });

    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(0))?;
    moved.set(true);
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(100))?;
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(200))?;
    let colors = solid_colors(&scene);
    assert_eq!(colors, [first_overlay, second_overlay]);
    Ok(())
}

#[test]
fn canvas_inside_inline_transition_component_refreshes_when_fast_path_blocked() -> TestResult {
    let width = State::new(10.dp());
    let read_width = width.clone();
    let sibling_tint = Animation::new(Color::rgb(0x0022_3344))?;
    let read_tint = sibling_tint.clone();
    let canvas_ink = Color::rgb(0x00aa_3388);
    let draws = Rc::new(Cell::new(0_u32));
    let count_draws = Rc::clone(&draws);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let read_width = read_width.clone();
        let read_tint = read_tint.clone();
        let count_draws = Rc::clone(&count_draws);
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            let read_width = read_width.clone();
            let count_draws = Rc::clone(&count_draws);
            ui.scoped("host", Modifier::new().size(120.dp(), 60.dp()), move |ui| {
                let read_width = read_width.clone();
                let count_draws = Rc::clone(&count_draws);
                ui.scoped(
                    "inline_child",
                    Modifier::new()
                        .size(80.dp(), 40.dp())
                        .transition(Tween::new(Duration::from_millis(200)).easing(Easing::Linear)),
                    move |ui| {
                        let read_width = read_width.clone();
                        let count_draws = Rc::clone(&count_draws);
                        ui.canvas(Size::new(80.dp(), 40.dp()), Modifier::new(), move |d| {
                            count_draws.set(count_draws.get() + 1);
                            d.fill(
                                Rect::new(0.dp(), 0.dp(), read_width.get(), 40.dp()),
                                canvas_ink,
                            );
                        });
                    },
                );
            });
            ui.scoped("other", Modifier::new().size(80.dp(), 20.dp()), move |ui| {
                ui.spacer(
                    80.dp(),
                    20.dp(),
                    Modifier::new().animated_background(read_tint.clone()),
                );
            });
        });
    });

    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(0))?;
    assert_eq!(draws.get(), 1);

    width.set(50.dp());
    sibling_tint.snap(Color::rgb(0x0055_6677))?;
    let before = view.stats();
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(16))?;
    assert_eq!(draws.get(), 2);
    assert_eq!(
        view.stats().painted_components - before.painted_components,
        1
    );
    assert!(!view.needs_frame());
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| *color == canvas_ink && rect.width == 50.dp())
    );
    Ok(())
}

#[test]
fn canvas_empty_transitions_and_sink_restart_after_fast_path_update() -> TestResult {
    let width = State::new(Dp::ZERO);
    let read_width = width.clone();
    let ink = Color::rgb(0x0099_5522);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let read_width = read_width.clone();
        ui.scoped("card", Modifier::new().size(120.dp(), 60.dp()), move |ui| {
            let read_width = read_width.clone();
            ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                ui.text("Before", Modifier::new());
                let read_width = read_width.clone();
                ui.canvas(Size::new(80.dp(), 20.dp()), Modifier::new(), move |d| {
                    let current = read_width.get();
                    if current > Dp::ZERO {
                        d.fill(Rect::new(0.dp(), 0.dp(), current, 20.dp()), ink);
                    }
                });
                ui.text("After", Modifier::new());
            });
        });
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(solid_colors(&scene), []);

    width.set(24.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| *color == ink && rect.width == 24.dp())
    );

    let before_empty = view.stats();
    width.set(Dp::ZERO);
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(solid_colors(&scene), []);
    assert_eq!(view.stats().paints, before_empty.paints);

    let before_non_empty = view.stats();
    width.set(44.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(view.stats().paints, before_non_empty.paints);
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| *color == ink && rect.width == 44.dp())
    );

    let mut restarted = Scene::default();
    advance_with(&mut restarted, &mut view, WINDOW, &mut Measure)?;
    assert!(
        fill_rects(&restarted)
            .iter()
            .any(|(rect, color)| *color == ink && rect.width == 44.dp())
    );
    Ok(())
}

#[test]
fn modal_inside_parent_with_child_slots_shuts_off_hits_below_in_paint_order() -> TestResult {
    let below_presses = Rc::new(Cell::new(0_u32));
    let modal_presses = Rc::new(Cell::new(0_u32));
    let inside_presses = Rc::new(Cell::new(0_u32));
    let count_below = Rc::clone(&below_presses);
    let count_modal = Rc::clone(&modal_presses);
    let count_inside = Rc::clone(&inside_presses);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let count_below = Rc::clone(&count_below);
        let count_modal = Rc::clone(&count_modal);
        let count_inside = Rc::clone(&count_inside);
        ui.scoped(
            "host",
            Modifier::new().size(160.dp(), 120.dp()),
            move |ui| {
                let count_below = Rc::clone(&count_below);
                let count_modal = Rc::clone(&count_modal);
                let count_inside = Rc::clone(&count_inside);
                ui.layout(
                    Arrangement::Overlay,
                    Modifier::new().size(160.dp(), 120.dp()),
                    move |ui| {
                        let count_below = Rc::clone(&count_below);
                        ui.scoped(
                            "below_slot",
                            Modifier::new().size(160.dp(), 120.dp()),
                            move |ui| {
                                let count_below = Rc::clone(&count_below);
                                ui.spacer(
                                    80.dp(),
                                    40.dp(),
                                    Modifier::new().on_activate(move |_| {
                                        count_below.set(count_below.get() + 1);
                                    }),
                                );
                            },
                        );
                        let count_modal = Rc::clone(&count_modal);
                        let count_inside = Rc::clone(&count_inside);
                        ui.layout(
                            Axis::Vertical,
                            Modifier::new()
                                .modal()
                                .offset(0.dp(), 40.dp())
                                .size(80.dp(), 80.dp()),
                            move |ui| {
                                let count_modal = Rc::clone(&count_modal);
                                ui.spacer(
                                    80.dp(),
                                    40.dp(),
                                    Modifier::new().on_activate(move |_| {
                                        count_modal.set(count_modal.get() + 1);
                                    }),
                                );
                                let count_inside = Rc::clone(&count_inside);
                                ui.scoped(
                                    "inside_modal_slot",
                                    Modifier::new().size(80.dp(), 40.dp()),
                                    move |ui| {
                                        let count_inside = Rc::clone(&count_inside);
                                        ui.spacer(
                                            80.dp(),
                                            40.dp(),
                                            Modifier::new().on_activate(move |_| {
                                                count_inside.set(count_inside.get() + 1);
                                            }),
                                        );
                                    },
                                );
                            },
                        );
                    },
                );
            },
        );
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    view.redraw = true;
    let before = view.stats();
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(view.stats().reused_components - before.reused_components, 3);

    activate_at(&mut view, Point::new(20.dp(), 20.dp()));
    activate_at(&mut view, Point::new(20.dp(), 60.dp()));
    activate_at(&mut view, Point::new(20.dp(), 100.dp()));
    assert_eq!(below_presses.get(), 0);
    assert_eq!(modal_presses.get(), 1);
    assert_eq!(inside_presses.get(), 1);
    Ok(())
}

#[test]
fn pointer_hover_inside_child_slot_reuses_parent_without_interaction_styles() -> TestResult {
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), |ui: &mut Ui| {
        ui.scoped("outer", Modifier::new().size(160.dp(), 80.dp()), |ui| {
            ui.scoped("child_btn", Modifier::new().size(80.dp(), 40.dp()), |ui| {
                ui.spacer(80.dp(), 40.dp(), Modifier::new().on_activate(|_| {}));
            });
        });
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    let before = view.stats();
    view.input(crate::view::InputEvent::Move(Point::new(20.dp(), 20.dp())));
    view.redraw = true;
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    let after = view.stats();
    assert_eq!(after.painted_components - before.painted_components, 1);
    assert_eq!(after.reused_components - before.reused_components, 1);
    Ok(())
}

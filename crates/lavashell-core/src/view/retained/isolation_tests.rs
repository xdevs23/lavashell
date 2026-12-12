// SPDX-License-Identifier: GPL-3.0-only
use crate::accessibility::Semantics;
use crate::animation::{Animation, Easing, Tween};
use crate::frame::FrameTime;
use crate::geometry::{Axis, Color, Point, Rect, Size, Viewport};
use crate::reactive::State;
use crate::scene::{Brush, DrawCommand, TextStyle};
use crate::scroll::ScrollState;
use crate::shape::Corners;
use crate::test_error::{Required, TestResult};
use crate::ui::{Modifier, NodeId, Ui};
use crate::units::{Density, Dp, DpExt};
use crate::view::test_scene::{Scene, advance_with, advance_with_timing};
use crate::view::test_text::repeated;
use crate::view::{InputEvent, TextMeasurer, View};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

const WINDOW: Viewport = Viewport::new(Size::new(Dp::new(240.0), Dp::new(160.0)), Density::ONE);

struct Measure;

impl TextMeasurer for Measure {
    fn measure(&mut self, text: &str, _: &TextStyle<Dp>, _: Dp) -> Size {
        Size::new(repeated(8.dp(), text.len()), 16.dp())
    }
}

fn leaf_generations(
    scene: &Scene,
) -> Vec<(
    crate::scene::tree::SceneNodeId,
    crate::scene::tree::ContentGeneration,
)> {
    scene
        .snapshot()
        .at(Duration::ZERO)
        .paint_order()
        .leaves()
        .map(|leaf| (leaf.key.node, leaf.content.generation()))
        .collect()
}

fn fill_rects(scene: &Scene) -> Vec<(Rect, Color)> {
    scene
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            DrawCommand::Fill {
                shape,
                brush: Brush::Solid(color),
            } => Some((shape.bounds(), color)),
            _ => None,
        })
        .collect()
}

fn component_id_tagged(view: &View, tag: &'static str) -> Option<NodeId> {
    view.nodes
        .iter()
        .find(|node| node.has_tag(&tag))
        .map(|node| node.id)
}

fn at_ms(ms: u64) -> FrameTime {
    let time = Duration::from_millis(ms);
    FrameTime {
        now: time,
        presentation: time,
        ..FrameTime::default()
    }
}

fn activate_at(view: &mut View, at: Point) {
    view.input(InputEvent::Move(at));
    view.input(InputEvent::Press(at));
    view.input(InputEvent::Release(at));
}

#[test]
fn dirty_paint_child_component_keeps_parent_painting_and_hits_intact() -> TestResult {
    let child_color = Animation::new(Color::rgb(0x0011_2233))?;
    let read_color = child_color.clone();
    let parent_presses = Rc::new(Cell::new(0_u32));
    let child_presses = Rc::new(Cell::new(0_u32));
    let count_parent = Rc::clone(&parent_presses);
    let count_child = Rc::clone(&child_presses);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let read_color = read_color.clone();
        let count_parent = Rc::clone(&count_parent);
        let count_child = Rc::clone(&count_child);
        ui.scoped(
            "outer",
            Modifier::new().tag("outer").size(200.dp(), 120.dp()),
            move |ui| {
                let read_color = read_color.clone();
                let count_parent = Rc::clone(&count_parent);
                let count_child = Rc::clone(&count_child);
                ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                    let count_parent = Rc::clone(&count_parent);
                    ui.text(
                        "Parent header",
                        Modifier::new()
                            .size(120.dp(), 30.dp())
                            .on_activate(move |_| count_parent.set(count_parent.get() + 1)),
                    );
                    let read_color = read_color.clone();
                    let count_child = Rc::clone(&count_child);
                    ui.scoped(
                        "child",
                        Modifier::new().size(120.dp(), 40.dp()),
                        move |ui| {
                            let count_child = Rc::clone(&count_child);
                            ui.spacer(
                                120.dp(),
                                40.dp(),
                                Modifier::new()
                                    .animated_background(read_color.clone())
                                    .on_activate(move |_| count_child.set(count_child.get() + 1)),
                            );
                        },
                    );
                });
            },
        );
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    let outer_id = component_id_tagged(&view, "outer").required("outer component id")?;
    let parent_items_before = Arc::clone(
        &view
            .retained
            .paintings
            .get(&outer_id)
            .required("outer painting")?
            .items,
    );
    let leaves_before = leaf_generations(&scene);
    let stats_before = view.stats();

    let updated = Color::rgb(0x00cc_3344);
    child_color.snap(updated)?;
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;

    let stats_after = view.stats();
    assert_eq!(stats_after.layouts, stats_before.layouts);
    assert_eq!(
        stats_after.painted_components - stats_before.painted_components,
        1
    );
    assert_eq!(
        stats_after.reused_components - stats_before.reused_components,
        1
    );
    let parent_items_after = &view
        .retained
        .paintings
        .get(&outer_id)
        .required("outer painting after child paint")?
        .items;
    assert!(Arc::ptr_eq(&parent_items_before, parent_items_after));

    let leaves_after = leaf_generations(&scene);
    assert_eq!(leaves_after.len(), leaves_before.len());
    assert_eq!(leaves_after[0], leaves_before[0]);
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(_, color)| *color == updated)
    );

    activate_at(&mut view, Point::new(20.dp(), 10.dp()));
    activate_at(&mut view, Point::new(20.dp(), 45.dp()));
    assert_eq!(parent_presses.get(), 1);
    assert_eq!(child_presses.get(), 1);
    Ok(())
}

struct IsolatedCanvasFixture {
    view: View,
    root_width: Animation<Dp>,
    card_width: State<Dp>,
    root_draws: Rc<Cell<u32>>,
    card_draws: Rc<Cell<u32>>,
    button_presses: Rc<Cell<u32>>,
    card_ink: Color,
}

fn isolated_canvas_fixture() -> Result<IsolatedCanvasFixture, crate::test_error::TestError> {
    let root_width = Animation::new(12.dp())?;
    let read_root = root_width.clone();
    let card_width = State::new(16.dp());
    let read_card = card_width.clone();
    let root_draws = Rc::new(Cell::new(0_u32));
    let card_draws = Rc::new(Cell::new(0_u32));
    let button_presses = Rc::new(Cell::new(0_u32));
    let count_root = Rc::clone(&root_draws);
    let count_card = Rc::clone(&card_draws);
    let count_button = Rc::clone(&button_presses);
    let root_ink = Color::rgb(0x0011_55aa);
    let card_ink = Color::rgb(0x00aa_5511);

    let view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let read_root = read_root.clone();
        let read_card = read_card.clone();
        let count_root = Rc::clone(&count_root);
        let count_card = Rc::clone(&count_card);
        let count_button = Rc::clone(&count_button);
        if let Err(error) = ui.motion().bind(&read_root) {
            ui.fail(error);
        }
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            ui.text("Root static", Modifier::new());
            let read_root = read_root.clone();
            let count_root = Rc::clone(&count_root);
            ui.canvas(Size::new(60.dp(), 20.dp()), Modifier::new(), move |d| {
                count_root.set(count_root.get() + 1);
                d.fill(
                    Rect::new(0.dp(), 0.dp(), read_root.get(), 20.dp()),
                    root_ink,
                );
            });
            let read_card = read_card.clone();
            let count_card = Rc::clone(&count_card);
            let count_button = Rc::clone(&count_button);
            ui.scoped(
                "card",
                Modifier::new().tag("card").size(160.dp(), 80.dp()),
                move |ui| {
                    let read_card = read_card.clone();
                    let count_card = Rc::clone(&count_card);
                    let count_button = Rc::clone(&count_button);
                    ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                        let count_button = Rc::clone(&count_button);
                        ui.text(
                            "Card static",
                            Modifier::new()
                                .size(100.dp(), 24.dp())
                                .on_activate(move |_| count_button.set(count_button.get() + 1)),
                        );
                        let read_card = read_card.clone();
                        let count_card = Rc::clone(&count_card);
                        ui.canvas(Size::new(60.dp(), 20.dp()), Modifier::new(), move |d| {
                            count_card.set(count_card.get() + 1);
                            d.fill(
                                Rect::new(0.dp(), 0.dp(), read_card.get(), 20.dp()),
                                card_ink,
                            );
                        });
                    });
                },
            );
        });
    });
    Ok(IsolatedCanvasFixture {
        view,
        root_width,
        card_width,
        root_draws,
        card_draws,
        button_presses,
        card_ink,
    })
}

#[test]
fn canvas_paint_dependencies_stay_isolated_from_component_and_root() -> TestResult {
    let IsolatedCanvasFixture {
        mut view,
        root_width,
        card_width,
        root_draws,
        card_draws,
        button_presses,
        card_ink,
    } = isolated_canvas_fixture()?;
    let mut scene = Scene::default();

    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(0))?;
    assert_eq!(root_draws.get(), 1);
    assert_eq!(card_draws.get(), 1);
    let card_id = component_id_tagged(&view, "card").required("card component id")?;
    let card_items_before = Arc::clone(
        &view
            .retained
            .paintings
            .get(&card_id)
            .required("card painting")?
            .items,
    );
    let leaves_before = leaf_generations(&scene);

    card_width.set(28.dp());
    assert!(!view.scope.is_dirty());
    assert!(!view.nodes.iter().any(crate::ui::Node::component_is_dirty));
    assert!(view.needs_frame());
    let stats_before = view.stats();
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(16))?;
    assert_eq!(card_draws.get(), 2);
    assert_eq!(root_draws.get(), 1);
    assert_eq!(
        view.stats().painted_components,
        stats_before.painted_components
    );
    let card_items_after = &view
        .retained
        .paintings
        .get(&card_id)
        .required("card painting after canvas update")?
        .items;
    assert!(Arc::ptr_eq(&card_items_before, card_items_after));
    let leaves_after = leaf_generations(&scene);
    assert_eq!(leaves_after[0], leaves_before[0]);
    assert_eq!(leaves_after[2], leaves_before[2]);
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| *color == card_ink && rect.width == 28.dp())
    );

    let linear = Tween::new(Duration::from_millis(200)).easing(Easing::Linear);
    root_width.animate_to(52.dp(), linear)?;
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(116))?;
    assert!(!view.scope.is_dirty());
    assert_eq!(root_draws.get(), 2);
    assert_eq!(card_draws.get(), 2);
    assert_eq!(
        view.stats().painted_components,
        stats_before.painted_components
    );

    card_width.set(36.dp());
    view.redraw = true;
    let stats_before_redraw = view.stats();
    advance_with_timing(&mut scene, &mut view, WINDOW, &mut Measure, at_ms(116))?;
    assert_eq!(
        view.stats().painted_components,
        stats_before_redraw.painted_components
    );
    assert_eq!(
        view.stats().reused_components,
        stats_before_redraw.reused_components + 1
    );
    assert_eq!(card_draws.get(), 3);
    assert_eq!(root_draws.get(), 2);
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| { *color == card_ink && rect.width == 36.dp() })
    );

    let card_bounds = view.bounds_of(&"card").required("card bounds")?;
    activate_at(
        &mut view,
        Point::new(card_bounds.x + 10.dp(), card_bounds.y + 10.dp()),
    );
    assert_eq!(button_presses.get(), 1);
    Ok(())
}

#[test]
fn canvas_removal_cleans_subscriptions_and_resize_redraws_with_new_size() -> TestResult {
    let present = State::new(true);
    let read_present = present.clone();
    let size = State::new(Size::new(40.dp(), 20.dp()));
    let read_size = size.clone();
    let ink = State::new(Color::rgb(0x0022_8844));
    let read_ink = ink.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let last_rect = Rc::new(Cell::new(Rect::default()));
    let count_draws = Rc::clone(&draws);
    let record_rect = Rc::clone(&last_rect);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        if read_present.get() {
            let read_ink = read_ink.clone();
            let count_draws = Rc::clone(&count_draws);
            let record_rect = Rc::clone(&record_rect);
            ui.canvas(read_size.get(), Modifier::new(), move |d| {
                count_draws.set(count_draws.get() + 1);
                record_rect.set(d.bounds);
                d.fill(d.bounds, read_ink.get());
            });
        }
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 1);
    assert_eq!(last_rect.get().size(), Size::new(40.dp(), 20.dp()));
    assert!(ink.is_read());

    size.set(Size::new(90.dp(), 50.dp()));
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 2);
    assert_eq!(last_rect.get().size(), Size::new(90.dp(), 50.dp()));

    present.set(false);
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert!(!ink.is_read());

    ink.set(Color::rgb(0x0099_1122));
    assert!(!view.needs_frame());
    assert_eq!(draws.get(), 2);
    Ok(())
}

#[test]
fn reused_parent_preserves_clipped_scrolled_transformed_hits_and_accessibility() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let child_color = Animation::new(Color::rgb(0x0022_4466))?;
    let read_color = child_color.clone();
    let child_presses = Rc::new(Cell::new(0_u32));
    let outer_presses = Rc::new(Cell::new(0_u32));
    let count_child = Rc::clone(&child_presses);
    let count_outer = Rc::clone(&outer_presses);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let list = list.clone();
        let read_color = read_color.clone();
        let count_child = Rc::clone(&count_child);
        let count_outer = Rc::clone(&count_outer);
        ui.scoped(
            "outer",
            Modifier::new().size(200.dp(), 140.dp()),
            move |ui| {
                let list = list.clone();
                let read_color = read_color.clone();
                let count_child = Rc::clone(&count_child);
                let count_outer = Rc::clone(&count_outer);
                ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                    let read_color = read_color.clone();
                    let count_child = Rc::clone(&count_child);
                    ui.scroll(
                        list.clone(),
                        Modifier::new()
                            .size(120.dp(), 80.dp())
                            .clip(Corners::default()),
                        move |ui| {
                            ui.spacer(120.dp(), 40.dp(), Modifier::new());
                            let read_color = read_color.clone();
                            let count_child = Rc::clone(&count_child);
                            ui.scoped(
                                "child",
                                Modifier::new()
                                    .offset(10.dp(), 0.dp())
                                    .size(80.dp(), 60.dp()),
                                move |ui| {
                                    let count_child = Rc::clone(&count_child);
                                    ui.spacer(
                                        80.dp(),
                                        60.dp(),
                                        Modifier::new()
                                            .tag("child-btn")
                                            .semantics(Semantics {
                                                name: Some(String::from("Child action")),
                                                ..Semantics::default()
                                            })
                                            .animated_background(read_color.clone())
                                            .on_activate(move |_| {
                                                count_child.set(count_child.get() + 1);
                                            }),
                                    );
                                },
                            );
                            ui.spacer(120.dp(), 120.dp(), Modifier::new());
                        },
                    );
                    let count_outer = Rc::clone(&count_outer);
                    ui.spacer(
                        120.dp(),
                        40.dp(),
                        Modifier::new()
                            .tag("outer-btn")
                            .on_activate(move |_| count_outer.set(count_outer.get() + 1)),
                    );
                });
            },
        );
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    scroll.jump_to(20.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;

    let before = view.stats();
    child_color.snap(Color::rgb(0x0088_22aa))?;
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    let after = view.stats();
    assert_eq!(after.painted_components - before.painted_components, 1);
    assert_eq!(after.reused_components - before.reused_components, 1);

    let child_bounds = view
        .bounds_of(&"child-btn")
        .required("child button bounds")?;
    assert_eq!(child_bounds, Rect::new(10.dp(), 20.dp(), 80.dp(), 60.dp()));
    let accessible = view
        .accessibility()
        .nodes
        .values()
        .find(|node| node.name.as_deref() == Some("Child action"))
        .required("accessible child action")?;
    assert_eq!(accessible.bounds, child_bounds);

    activate_at(&mut view, Point::new(20.dp(), 50.dp()));
    assert_eq!(child_presses.get(), 1);
    assert_eq!(outer_presses.get(), 0);

    activate_at(&mut view, Point::new(20.dp(), 95.dp()));
    assert_eq!(child_presses.get(), 1);
    assert_eq!(outer_presses.get(), 1);
    Ok(())
}

#[test]
fn offscreen_animated_canvas_skips_draw_until_scrolled_into_view() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let tick = State::new(0_u32);
    let read_tick = tick.clone();
    let draws = Rc::new(Cell::new(0_u32));
    let count_draws = Rc::clone(&draws);
    let ink = Color::rgb(0x0033_99cc);

    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui: &mut Ui| {
        let read_tick = read_tick.clone();
        let count_draws = Rc::clone(&count_draws);
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
                let read_tick = read_tick.clone();
                let count_draws = Rc::clone(&count_draws);
                ui.scoped(
                    "offscreen_card",
                    Modifier::new()
                        .size(100.dp(), 40.dp())
                        .clip(Corners::default()),
                    move |ui| {
                        let read_tick = read_tick.clone();
                        let count_draws = Rc::clone(&count_draws);
                        ui.canvas(Size::new(100.dp(), 40.dp()), Modifier::new(), move |d| {
                            count_draws.set(count_draws.get() + 1);
                            let width = Dp::new(f64::from(read_tick.get() + 1) * 10.0);
                            d.fill(Rect::new(0.dp(), 0.dp(), width, 40.dp()), ink);
                        });
                    },
                );
                ui.spacer(100.dp(), 400.dp(), Modifier::new());
            },
        );
    });

    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 0);

    scroll.jump_to(400.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 1);

    let before_tick = view.stats();
    tick.set(1);
    assert!(view.needs_frame());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 2);
    assert_eq!(view.stats().paints, before_tick.paints);
    assert_eq!(
        view.stats().painted_components,
        before_tick.painted_components
    );

    scroll.jump_to(Dp::ZERO);
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    tick.set(2);
    assert!(!view.needs_frame());
    assert_eq!(draws.get(), 2);

    scroll.jump_to(400.dp());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 3);
    assert!(
        fill_rects(&scene)
            .iter()
            .any(|(rect, color)| { *color == ink && rect.width == 30.dp() })
    );

    tick.set(3);
    assert!(view.needs_frame());
    advance_with(&mut scene, &mut view, WINDOW, &mut Measure)?;
    assert_eq!(draws.get(), 4);
    Ok(())
}

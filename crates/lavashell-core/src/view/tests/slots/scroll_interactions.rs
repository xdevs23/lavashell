// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::accessibility::Role;
use crate::geometry::Insets;
use crate::preferences::{MOTION, MotionPreference};
use crate::style::{BorderStyle, INTERACTION_STYLE, InteractionStyle, TooltipStyle};
use crate::units::NonNegativeDp;
use std::rc::Rc;

fn update_slots(scene: &mut Scene, view: &mut View, time_ms: u64) -> Result<SlotUpdate, TestError> {
    let time = Duration::from_millis(time_ms);
    let timing = FrameTime {
        now: time,
        presentation: time,
        ..FrameTime::default()
    };
    let viewport = Viewport::new(WINDOW_SIZE, Density::ONE);
    Ok(update_slots_into_at(view, viewport, timing, scene)?)
}

pub(in crate::view) fn tooltip_style() -> InteractionStyle {
    let tooltip = TooltipStyle {
        text: TextStyle::new("sans-serif", 10.sp(), Color::WHITE),
        background: Color::TRANSPARENT,
        border: BorderStyle {
            brush: Color::WHITE.into(),
            width: NonNegativeDp::ZERO,
            radius: 4.dp(),
        },
        padding: Insets::all(4.dp()),
        gap: 6.dp(),
    };
    InteractionStyle {
        tooltip: Some(tooltip),
        ..InteractionStyle::default()
    }
}

fn assert_no_compose_or_paint(before: ViewStats, after: ViewStats) {
    assert_eq!(after.root_compositions, before.root_compositions);
    assert_eq!(after.component_compositions, before.component_compositions);
    assert_eq!(after.painted_components, before.painted_components);
    assert_eq!(after.layouts, before.layouts);
    assert_eq!(after.paints, before.paints);
}

#[test]
fn focused_text_field_and_text_handler_update_session_on_the_slot_frame() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            list.clone(),
            Modifier::new().size(200.dp(), 100.dp()),
            |ui| {
                ui.spacer(200.dp(), 40.dp(), Modifier::new());
                ui.text_input(
                    "hello",
                    TextFieldOptions::default(),
                    Modifier::new().tag("field").size(200.dp(), 40.dp()),
                    |_| {},
                );
                ui.spacer(
                    200.dp(),
                    40.dp(),
                    Modifier::new().tag("handler").on_text(|_| true),
                );
                ui.spacer(200.dp(), 200.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"field")?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 10)?;
    let before_stats = view.stats();
    let before_caret = view
        .text_session()
        .and_then(|session| session.caret_rect)
        .required("the initial caret rect")?;

    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 25.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 20)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(before_stats, view.stats());
    let after_caret = view
        .text_session()
        .and_then(|session| session.caret_rect)
        .required("the scrolled caret rect")?;
    assert_eq!(
        (after_caret.x, after_caret.y),
        (before_caret.x, before_caret.y - 25.dp())
    );

    press_and_release(&mut view, &"handler")?;
    assert!(view.text_session().is_some());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 30)?;
    let handler_caret = view
        .text_session()
        .and_then(|session| session.caret_rect)
        .required("the text handler caret rect")?;
    assert_eq!(handler_caret.y, 55.dp());

    let before_clip = view.stats();
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 150.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 40)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(before_clip, view.stats());
    assert_eq!(view.text_session(), None);
    Ok(())
}

#[test]
fn cursor_updates_under_a_still_pointer_during_slot_only_wheel_scroll() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            |ui| {
                ui.spacer(100.dp(), 40.dp(), Modifier::new().cursor(Cursor::Pointer));
                ui.spacer(100.dp(), 40.dp(), Modifier::new().cursor(Cursor::Text));
                ui.spacer(100.dp(), 120.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.input(InputEvent::Move(Point::new(50.dp(), 20.dp())));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 5)?;
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Pointer));
    let before = view.stats();

    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 20.dp()),
        delta: Point::new(Dp::ZERO, 40.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 10)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(before, view.stats());
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    Ok(())
}

#[test]
fn active_or_newly_hovered_tooltip_falls_back_to_compose_and_repositions() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let list = list.clone();
        ui.provide(&INTERACTION_STYLE, tooltip_style(), move |ui| {
            ui.scroll(
                list.clone(),
                Modifier::new().size(100.dp(), 100.dp()),
                |ui| {
                    ui.spacer(
                        100.dp(),
                        40.dp(),
                        Modifier::new().tag("first").tooltip("First"),
                    );
                    ui.spacer(100.dp(), 40.dp(), Modifier::new().tag("plain"));
                    ui.spacer(
                        100.dp(),
                        40.dp(),
                        Modifier::new().tag("second").tooltip("Second"),
                    );
                    ui.spacer(100.dp(), 80.dp(), Modifier::new());
                },
            );
        });
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;

    view.input(InputEvent::Move(Point::new(50.dp(), 20.dp())));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 5)?;
    let tooltip_rect = |scene: &Scene, label: &str| {
        scene
            .commands()
            .into_iter()
            .find_map(|command| match command {
                DrawCommand::Text { text, rect, .. } if text == label => Some(rect),
                _ => None,
            })
    };
    let initial = tooltip_rect(&scene, "First").required("the first tooltip")?;

    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 20.dp()),
        delta: Point::new(Dp::ZERO, 15.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 10)?,
        SlotUpdate::NeedsCompose
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 10)?;
    let moved = tooltip_rect(&scene, "First").required("the moved tooltip")?;
    assert_eq!(moved.y, initial.y - 15.dp());

    view.input(InputEvent::Move(Point::new(50.dp(), 45.dp())));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 20)?;
    assert_eq!(tooltip_rect(&scene, "First"), None);
    assert_eq!(tooltip_rect(&scene, "Second"), None);

    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 45.dp()),
        delta: Point::new(Dp::ZERO, 40.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 30)?,
        SlotUpdate::NeedsCompose
    );
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 30)?;
    assert!(tooltip_rect(&scene, "Second").is_some());
    Ok(())
}

fn accessible_scroll_view(scroll: &ScrollState) -> View {
    let list = scroll.clone();
    let view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(
                100.dp(),
                20.dp(),
                Modifier::new().tag("button").on_activate(|_| {}),
            );
            ui.scroll(
                list.clone(),
                Modifier::new().tag("scroller").size(100.dp(), 100.dp()),
                |ui| {
                    for row in 0..5_u32 {
                        ui.spacer(
                            100.dp(),
                            40.dp(),
                            Modifier::new()
                                .tag(("row", row))
                                .semantics_with(|semantics| {
                                    semantics.role = Some(Role::ListItem);
                                }),
                        );
                    }
                },
            );
        });
    });
    view.provide(&MOTION, MotionPreference::Reduced);
    view
}

#[test]
fn accessibility_focus_updates_on_edge_scroll_and_bounds_follow_slots_when_active() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut scene = Scene::default();
    let mut view = accessible_scroll_view(&scroll);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;

    press_and_release(&mut view, &"button")?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 5)?;
    let button_id = view.nodes[view.index_tagged(&"button").required("button")?].id;
    let scroller_id = view.nodes[view.index_tagged(&"scroller").required("scroller")?].id;
    assert_eq!(view.accessibility().focus, Some(button_id));

    let builds_before_drag = view.stats().accessibility_builds;
    let revision_before = view.accessibility().revision;
    view.input(InputEvent::TouchDown(finger_at_millis(
        touch(1),
        Point::new(50.dp(), 50.dp()),
        10,
    )));
    view.input(InputEvent::TouchMove(finger_at_millis(
        touch(1),
        Point::new(50.dp(), 70.dp()),
        20,
    )));
    assert_eq!(view.focus(), Some(scroller_id));
    assert_eq!(view.accessibility().focus, Some(scroller_id));
    assert!(view.accessibility().revision > revision_before);
    assert_eq!(view.stats().accessibility_builds, builds_before_drag);
    view.input(InputEvent::TouchUp(finger_at_millis(
        touch(1),
        Point::new(50.dp(), 70.dp()),
        25,
    )));

    view.set_accessibility_text_geometry(true);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 30)?;
    let row0_id = view.nodes[view.index_tagged(&("row", 0_u32)).required("row 0")?].id;
    let row3_id = view.nodes[view.index_tagged(&("row", 3_u32)).required("row 3")?].id;
    assert_eq!(
        view.accessibility().nodes[&row0_id].bounds,
        Rect::new(Dp::ZERO, 20.dp(), 100.dp(), 40.dp())
    );
    assert_eq!(view.accessibility().nodes[&row3_id].visible_bounds, None);

    let active_before = view.stats();
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 40.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 40)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(active_before, view.stats());
    assert_eq!(
        view.stats().accessibility_builds,
        active_before.accessibility_builds + 1
    );
    assert_eq!(
        view.accessibility().nodes[&row0_id].bounds,
        Rect::new(Dp::ZERO, -20.dp(), 100.dp(), 40.dp())
    );
    assert_eq!(view.accessibility().nodes[&row0_id].visible_bounds, None);
    assert_eq!(
        view.accessibility().nodes[&row3_id].bounds,
        Rect::new(Dp::ZERO, 100.dp(), 100.dp(), 40.dp())
    );
    assert_eq!(
        view.accessibility().nodes[&row3_id].visible_bounds,
        Some(Rect::new(Dp::ZERO, 100.dp(), 100.dp(), 20.dp()))
    );

    view.set_accessibility_text_geometry(false);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 50)?;
    let inactive_before = view.stats();
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 20.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 60)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(inactive_before, view.stats());
    assert_eq!(
        view.stats().accessibility_builds,
        inactive_before.accessibility_builds
    );
    Ok(())
}

#[test]
fn a_graft_inside_a_scrolled_container_moves_and_receives_input_through_slots() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let inbox = Rc::new(GraftInbox::default());
    let input: Rc<dyn GraftInput> = inbox.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let input = Rc::clone(&input);
        ui.scroll(
            list.clone(),
            Modifier::new().size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(100.dp(), 60.dp(), Modifier::new());
                ui.graft(
                    namespace,
                    Size::new(80.dp(), 40.dp()),
                    Rc::clone(&input),
                    Modifier::new().tag("graft"),
                );
                ui.spacer(100.dp(), 100.dp(), Modifier::new());
            },
        );
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let before = view.stats();

    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, 40.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 10)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(before, view.stats());
    assert_eq!(
        view.tagged_bounds(&"graft")?,
        Rect::new(Dp::ZERO, 20.dp(), 80.dp(), 40.dp())
    );

    let _initial_events = inbox.take();
    view.input(InputEvent::Move(Point::new(30.dp(), 35.dp())));
    let delivered = inbox.take();
    assert!(delivered.iter().any(|delivery| matches!(
        delivery,
        GraftDelivery::Forwarded(InputEvent::Move(point))
            if *point == Point::new(30.dp(), 15.dp())
    )));
    Ok(())
}

#[test]
fn semantic_geometry_skips_clip_allocation_when_accessibility_is_inactive() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut scene = Scene::default();
    let mut view = accessible_scroll_view(&scroll);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(
        view.accessibility
            .geometry
            .values()
            .all(|geometry| geometry.outer_clips.is_none())
    );

    view.set_accessibility_text_geometry(true);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 10)?;
    let button_id = view.nodes[view.index_tagged(&"button").required("button")?].id;
    let row0_id = view.nodes[view.index_tagged(&("row", 0_u32)).required("row 0")?].id;
    assert!(
        view.accessibility.geometry[&button_id]
            .outer_clips
            .is_none()
    );
    assert!(view.accessibility.geometry[&row0_id].outer_clips.is_some());
    Ok(())
}

#[test]
fn slot_only_scroll_repairs_focus_and_notifies_grafts() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let list = scroll.clone();
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let inbox = Rc::new(GraftInbox::default());
    let input: Rc<dyn GraftInput> = inbox.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let input = Rc::clone(&input);
        ui.scroll(
            list.clone(),
            Modifier::new().tag("scroller").size(100.dp(), 100.dp()),
            move |ui| {
                ui.spacer(
                    100.dp(),
                    40.dp(),
                    Modifier::new().tag("row").on_activate(|_| {}),
                );
                ui.graft(
                    namespace,
                    Size::new(100.dp(), 40.dp()),
                    Rc::clone(&input),
                    Modifier::new().tag("graft"),
                );
                ui.spacer(100.dp(), 200.dp(), Modifier::new());
            },
        );
    });
    view.provide(&MOTION, MotionPreference::Reduced);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let scroller_id = view.nodes[view.index_tagged(&"scroller").required("scroller")?].id;

    press_and_release(&mut view, &"row")?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 10)?;
    let before = view.stats();
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 10.dp()),
        delta: Point::new(Dp::ZERO, 100.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 20)?,
        SlotUpdate::Updated
    );
    assert_no_compose_or_paint(before, view.stats());
    assert_eq!(view.focus(), Some(scroller_id));
    assert_eq!(view.accessibility().focus, Some(scroller_id));

    scroll.jump_to(Dp::ZERO);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 30)?;
    press_and_release(&mut view, &"graft")?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 35)?;
    let _focus_events = inbox.take();
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 10.dp()),
        delta: Point::new(Dp::ZERO, 120.dp()),
    });
    assert_eq!(
        update_slots(&mut scene, &mut view, 40)?,
        SlotUpdate::Updated
    );
    assert_eq!(view.focus(), Some(scroller_id));
    assert!(inbox.take().iter().any(|delivery| matches!(
        delivery,
        GraftDelivery::Forwarded(InputEvent::WindowFocus(false))
    )));
    Ok(())
}

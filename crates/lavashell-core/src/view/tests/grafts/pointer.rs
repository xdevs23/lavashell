// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Easing, Tween};
use crate::geometry::Color;
use crate::view::frame_into;

const HOST_SIZE: Size = Size::new(Dp::new(400.0), Dp::new(300.0));
const GRAFT_SIZE: Size = Size::new(Dp::new(200.0), Dp::new(100.0));
const GUEST_FILL: Color = Color::rgb(0x0020_c060);

struct Moved {
    view: View,
    scene: Scene,
    inbox: Rc<GraftInbox>,
    pushed: State<bool>,
    shown: State<bool>,
}

impl Moved {
    fn composed() -> Result<Self, TestError> {
        let mut scene = Scene::default();
        let namespace = scene.create_namespace()?;
        let (inbox, input) = inbox();
        let (pushed, shown) = (State::new(false), State::new(true));
        let (pushing, showing) = (pushed.clone(), shown.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let window = Modifier::new()
                .size(300.dp(), 150.dp())
                .clip(Corners::default());
            ui.layout(Axis::Vertical, window, |ui| {
                let lead = if pushing.get() { 200.dp() } else { 10.dp() };
                ui.spacer(10.dp(), lead, Modifier::new());
                if showing.get() {
                    let graft = Modifier::new().tag("graft");
                    ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), graft);
                }
            });
        });
        advance(&mut scene, &mut view, HOST_SIZE, 0)?;
        assert_eq!(delivered(&inbox), [InputEvent::WindowFocus(false)]);
        view.input(InputEvent::Press(local(5.0, 15.0)));
        assert_eq!(
            delivered(&inbox),
            [
                InputEvent::Press(local(5.0, 5.0)),
                InputEvent::WindowFocus(true)
            ]
        );
        Ok(Self {
            view,
            scene,
            inbox,
            pushed,
            shown,
        })
    }

    fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, HOST_SIZE, 16)
    }
}

#[test]
fn a_pressed_graft_clipped_out_mid_press_still_gets_the_moves_and_the_release() -> TestResult {
    let mut moved = Moved::composed()?;
    moved.pushed.set(true);
    moved.frame()?;
    assert_eq!(delivered(&moved.inbox), [InputEvent::WindowFocus(false)]);
    let clipped_out = moved.view.tagged_bounds(&"graft")?;
    assert!(clipped_out.y >= 150.dp());
    let inside_graft = Point::new(8.dp(), 20.dp() - clipped_out.y);
    moved.view.input(InputEvent::Move(local(8.0, 20.0)));
    moved.view.input(InputEvent::Release(local(8.0, 20.0)));
    assert_eq!(
        delivered(&moved.inbox),
        [
            InputEvent::Move(inside_graft),
            InputEvent::Release(inside_graft),
            InputEvent::Leave,
        ]
    );
    moved.view.input(InputEvent::Move(local(9.0, 20.0)));
    assert_eq!(delivered(&moved.inbox), []);
    Ok(())
}

#[test]
fn a_pressed_graft_that_leaves_the_composition_mid_press_has_its_pointer_cancelled() -> TestResult {
    let mut moved = Moved::composed()?;
    moved.shown.set(false);
    moved.frame()?;
    assert_eq!(
        delivered(&moved.inbox),
        [
            InputEvent::CancelPointer,
            InputEvent::Leave,
            InputEvent::WindowFocus(false),
        ]
    );
    moved.view.input(InputEvent::Move(local(8.0, 20.0)));
    moved.view.input(InputEvent::Release(local(8.0, 20.0)));
    assert_eq!(delivered(&moved.inbox), []);
    Ok(())
}

#[test]
fn a_press_dragged_out_of_a_graft_and_released_outside_ends_with_a_leave() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let (inbox, input) = inbox();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new().padding(20.dp()), |ui| {
            ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), Modifier::new());
        });
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    assert_eq!(delivered(&inbox), [InputEvent::WindowFocus(false)]);
    for input in [
        InputEvent::Move(local(30.0, 30.0)),
        InputEvent::Press(local(30.0, 30.0)),
        InputEvent::Move(local(300.0, 250.0)),
        InputEvent::Release(local(300.0, 250.0)),
        InputEvent::Move(local(310.0, 250.0)),
    ] {
        view.input(input);
    }
    assert_eq!(
        delivered(&inbox),
        [
            InputEvent::Move(local(10.0, 10.0)),
            InputEvent::Press(local(10.0, 10.0)),
            InputEvent::WindowFocus(true),
            InputEvent::Move(local(280.0, 230.0)),
            InputEvent::Release(local(280.0, 230.0)),
            InputEvent::Leave,
        ]
    );
    Ok(())
}

#[test]
fn a_touch_drag_from_a_graft_scrolls_the_host_and_cancels_the_touch_at_the_graft() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let (inbox, input) = inbox();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let list = Modifier::new().size(300.dp(), 150.dp());
        ui.scroll(Axis::Vertical, list, |ui| {
            let graft = Modifier::new().tag("graft");
            ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), graft);
            ui.spacer(10.dp(), 400.dp(), Modifier::new());
        });
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    assert_eq!(delivered(&inbox), [InputEvent::WindowFocus(false)]);
    let before = view.tagged_bounds(&"graft")?;
    view.input(InputEvent::TouchDown(finger(1, local(50.0, 80.0))));
    let pressed = delivered(&inbox);
    assert_eq!(
        pressed.first(),
        Some(&InputEvent::TouchDown(finger(1, local(50.0, 80.0))))
    );
    view.input(InputEvent::TouchMove(finger(1, local(50.0, 20.0))));
    assert_eq!(
        delivered(&inbox),
        [
            InputEvent::TouchCancel(touch(1)),
            InputEvent::WindowFocus(false)
        ]
    );
    view.input(InputEvent::TouchMove(finger(1, local(50.0, 10.0))));
    view.input(InputEvent::TouchUp(finger(1, local(50.0, 10.0))));
    advance(&mut scene, &mut view, HOST_SIZE, 16)?;
    assert!(
        !delivered(&inbox)
            .iter()
            .any(|event| matches!(event, InputEvent::TouchMove(_) | InputEvent::TouchUp(_)))
    );
    assert!(view.tagged_bounds(&"graft")?.y < before.y);
    Ok(())
}

#[test]
fn a_mouse_drag_from_a_graft_in_a_scroll_view_stays_with_the_graft() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let (inbox, input) = inbox();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let list = Modifier::new().size(300.dp(), 150.dp());
        ui.scroll(Axis::Vertical, list, |ui| {
            ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), Modifier::new());
            ui.spacer(10.dp(), 400.dp(), Modifier::new());
        });
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    assert_eq!(delivered(&inbox), [InputEvent::WindowFocus(false)]);
    view.input(InputEvent::Press(local(50.0, 80.0)));
    view.input(InputEvent::Move(local(50.0, 20.0)));
    view.input(InputEvent::Release(local(50.0, 20.0)));
    assert_eq!(
        delivered(&inbox),
        [
            InputEvent::Press(local(50.0, 80.0)),
            InputEvent::WindowFocus(true),
            InputEvent::Move(local(50.0, 20.0)),
            InputEvent::Release(local(50.0, 20.0)),
        ]
    );
    Ok(())
}

fn linear(ms: u64) -> Tween {
    Tween::new(Duration::from_millis(ms))
        .easing(Easing::Linear)
        .preserve_velocity(false)
}

fn graft_counts(scene: &Scene, namespace: NamespaceId) -> usize {
    (grafted_namespaces(scene).into_iter())
        .filter(|(_, grafted)| *grafted == namespace)
        .count()
}

#[test]
fn a_departing_graft_and_a_new_graft_of_its_namespace_show_the_namespace_once() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let input = unobserved_input();
    let (replaced, kept) = (State::new(false), State::new(true));
    let (replacing, keeping) = (replaced.clone(), kept.clone());
    let fading = Transition {
        bounds: BoundsMotion::Instant,
        ..Transition::new(linear(200))
    }
    .exit(Presence::fade());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (key, shown) = if replacing.get() {
            ("new", keeping.get())
        } else {
            ("old", true)
        };
        if shown {
            ui.key(key, Modifier::new().transition(fading), |ui| {
                ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), Modifier::new());
            });
        }
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    assert_eq!(graft_counts(&scene, namespace), 1);
    replaced.set(true);
    advance(&mut scene, &mut view, HOST_SIZE, 16)?;
    assert_eq!(graft_counts(&scene, namespace), 1);
    advance(&mut scene, &mut view, HOST_SIZE, 50)?;
    assert_eq!(graft_counts(&scene, namespace), 1);
    kept.set(false);
    advance(&mut scene, &mut view, HOST_SIZE, 66)?;
    assert_eq!(graft_counts(&scene, namespace), 1);
    advance(&mut scene, &mut view, HOST_SIZE, 1000)?;
    assert_eq!(graft_counts(&scene, namespace), 0);
    Ok(())
}

fn guest_fill() -> View {
    View::new(crate::platform::fixture::facts(), |ui| {
        let fill = Modifier::new().background(GUEST_FILL);
        ui.spacer(GRAFT_SIZE.width, GRAFT_SIZE.height, fill);
    })
}

fn guest_fills(scene: &Scene) -> usize {
    (scene.commands().iter())
        .filter(|command| {
            matches!(command, DrawCommand::Fill { brush, .. } if *brush == GUEST_FILL.into())
        })
        .count()
}

#[test]
fn removing_the_namespace_of_a_scaled_graft_leaves_the_graft_empty_and_the_host_composing()
-> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let input = unobserved_input();
    let (lead, shown) = (State::new(false), State::new(true));
    let (leading, showing) = (lead.clone(), shown.clone());
    let twice = Positive::try_new(2.0)?;
    let mut host = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new().padding(60.dp()), |ui| {
            if leading.get() {
                ui.spacer(10.dp(), 10.dp(), Modifier::new());
            }
            if showing.get() {
                let graft = Modifier::new().visual_scale(twice).tag("graft");
                ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), graft);
            }
        });
    });
    advance(&mut scene, &mut host, HOST_SIZE, 0)?;
    let viewport =
        (host.graft_viewports().get(&namespace).copied()).required("a graft viewport")?;
    assert_eq!(viewport.size, GRAFT_SIZE);
    assert_eq!(
        host.tagged_bounds(&"graft")?.size(),
        Size::new(400.dp(), 200.dp())
    );
    let mut guest = guest_fill();
    frame_into(
        &mut guest,
        viewport,
        &mut Metrics,
        &mut scene.grafted(namespace)?,
    )
    .without_failures()?;
    assert_eq!(guest_fills(&scene), 1);
    scene.remove_namespace(namespace)?;
    lead.set(true);
    advance(&mut scene, &mut host, HOST_SIZE, 16)?;
    assert_eq!(guest_fills(&scene), 0);
    assert_eq!(host.graft_viewports().len(), 1);
    shown.set(false);
    advance(&mut scene, &mut host, HOST_SIZE, 32)?;
    assert_eq!(grafted_namespaces(&scene), []);
    assert!(host.graft_viewports().is_empty());
    Ok(())
}

#[test]
fn a_pointer_over_a_graft_shows_the_cursor_of_its_guest_unless_the_graft_gives_one() -> TestResult {
    let mut scene = Scene::default();
    let (open, given) = (scene.create_namespace()?, scene.create_namespace()?);
    let input = unobserved_input();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            let size = Size::new(40.dp(), 20.dp());
            ui.graft(open, size, Rc::clone(&input), Modifier::new().tag("open"));
            let cursor = Modifier::new().tag("given").cursor(Cursor::Text);
            ui.graft(given, size, Rc::clone(&input), cursor);
        });
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    view.input(InputEvent::Move(view.tagged_center(&"open")?));
    assert_eq!(view.cursor(), ShownCursor::Grafted(open));
    let pressed_at = view.tagged_center(&"open")?;
    view.input(InputEvent::Press(pressed_at));
    view.input(InputEvent::Move(local(300.0, 250.0)));
    assert_eq!(view.cursor(), ShownCursor::Grafted(open));
    view.input(InputEvent::Release(local(300.0, 250.0)));
    view.input(InputEvent::Move(view.tagged_center(&"given")?));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::ui::InputKind;

#[derive(Clone, Copy, PartialEq)]
enum Shield {
    Passing,
    Stopping,
    Blocking(InputKind),
}

impl Shield {
    fn propagation(self) -> InputPropagation {
        match self {
            Self::Passing => InputPropagation::default(),
            Self::Stopping => InputPropagation::Stop,
            Self::Blocking(kind) => InputPropagation::Pass(InputFilter::default().block(kind)),
        }
    }
}

const CONTROL_Q: Shortcut = Shortcut::control(Key::Character('q'));
const CONTROL_W: Shortcut = Shortcut::control(Key::Character('w'));
const SPACE: InputEvent = InputEvent::Key {
    key: Key::Space,
    shift: false,
};
const F11: InputEvent = InputEvent::Key {
    key: Key::F11,
    shift: false,
};
const GRAFT_ORIGIN: Point = Point::new(Dp::new(20.0), Dp::new(50.0));
const WHEEL: Point = Point::new(Dp::ZERO, Dp::new(24.0));
const HOST_SIZE: Size = Size::new(Dp::new(400.0), Dp::new(300.0));

fn at_graft(x: f64, y: f64) -> Point {
    GRAFT_ORIGIN.offset(Dp::new(x), Dp::new(y))
}

struct Host {
    view: View,
    scene: Scene,
    heard: State<Vec<Heard>>,
    shield: State<Shield>,
    inbox: Rc<GraftInbox>,
}

impl Host {
    fn composed() -> Result<Self, TestError> {
        let mut scene = Scene::default();
        let namespace = scene.create_namespace()?;
        let (inbox, input) = inbox();
        let (heard, shield) = (State::new(Vec::new()), State::new(Shield::Passing));
        let (hearing, shielding) = (heard.clone(), shield.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let claimed = hearing.clone();
            let claims_control_q = InputFilter::default().intercept(move |input| {
                let claims = *input == InputEvent::Shortcut(CONTROL_Q);
                if claims {
                    claimed.update(|heard| heard.push(Heard::Intercepted(CONTROL_Q)));
                }
                claims
            });
            let root = (listening("root", &hearing))
                .input_propagation(InputPropagation::Pass(claims_control_q))
                .size(HOST_SIZE.width, HOST_SIZE.height);
            let container = (listening("container", &hearing))
                .input_propagation(shielding.get().propagation())
                .padding(20.dp());
            ui.layout(Axis::Vertical, root, |ui| {
                ui.layout(Axis::Vertical, container, |ui| {
                    ui.spacer(10.dp(), 30.dp(), Modifier::new());
                    let size = Size::new(200.dp(), 100.dp());
                    let graft = Modifier::new().tag("graft");
                    ui.graft(namespace, size, Rc::clone(&input), graft);
                });
            });
        });
        advance(&mut scene, &mut view, HOST_SIZE, 0)?;
        assert_eq!(delivered(&inbox), [InputEvent::WindowFocus(false)]);
        Ok(Self {
            view,
            scene,
            heard,
            shield,
            inbox,
        })
    }

    fn shielded(&mut self, shield: Shield) -> TestResult {
        self.shield.set(shield);
        advance(&mut self.scene, &mut self.view, HOST_SIZE, 16)
    }

    fn focus_graft(&mut self) -> TestResult {
        press_and_release_at(&mut self.view, at_graft(100.0, 50.0));
        advance(&mut self.scene, &mut self.view, HOST_SIZE, 0)?;
        assert!(self.view.tagged_state(&"graft")?.focus.focused);
        assert_eq!(
            delivered(&self.inbox),
            [
                InputEvent::Press(local(100.0, 50.0)),
                InputEvent::WindowFocus(true),
                InputEvent::Release(local(100.0, 50.0)),
            ]
        );
        Ok(())
    }

    fn input(&mut self, inputs: impl IntoIterator<Item = InputEvent>) -> Vec<Heard> {
        for input in inputs {
            self.view.input(input);
        }
        self.heard_since()
    }

    fn heard_since(&mut self) -> Vec<Heard> {
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }

    fn answered_unhandled(&mut self) -> Result<(Vec<Answer>, Vec<Heard>), TestError> {
        let answers = (self.inbox.take().into_iter())
            .map(|delivery| match delivery {
                GraftDelivery::Offered(_, ticket) => {
                    Ok(answer(self.view.bubble_unhandled(ticket)?))
                }
                GraftDelivery::Forwarded(_) => Err(TestError::Absent("a bubble ticket")),
            })
            .collect::<Result<_, TestError>>()?;
        Ok((answers, self.heard_since()))
    }
}

#[test]
fn a_root_intercept_claims_a_shortcut_before_the_focused_graft_sees_it() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    let heard = host.input([
        InputEvent::Shortcut(CONTROL_Q),
        InputEvent::Shortcut(CONTROL_W),
    ]);
    assert_eq!(heard, [Heard::Intercepted(CONTROL_Q)]);
    assert_eq!(
        answerable(&host.inbox),
        [(InputEvent::Shortcut(CONTROL_W), true)]
    );
    Ok(())
}

#[test]
fn a_stopping_container_keeps_every_input_from_the_graft_inside_it() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    host.shielded(Shield::Stopping)?;
    assert_eq!(
        delivered(&host.inbox),
        [InputEvent::Leave, InputEvent::WindowFocus(false)]
    );
    let inside = at_graft(5.0, 5.0);
    let heard = host.input([
        SPACE,
        InputEvent::Scroll {
            at: inside,
            delta: WHEEL,
        },
        InputEvent::Move(inside),
        InputEvent::Press(inside),
        InputEvent::Release(inside),
        InputEvent::TouchDown(finger(1, inside)),
        InputEvent::TouchUp(finger(1, inside)),
    ]);
    assert_eq!(delivered(&host.inbox), []);
    assert!(heard.contains(&Heard::Wheel("container", WHEEL.y)));
    Ok(())
}

#[test]
fn a_space_the_graft_handles_stays_there_and_an_unhandled_f11_bubbles_to_the_host() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    assert_eq!(host.input([SPACE]), []);
    assert_eq!(answerable(&host.inbox), [(SPACE, true)]);
    assert_eq!(host.heard_since(), []);
    assert_eq!(host.input([F11]), []);
    let f11 = Shortcut::key(Key::F11);
    assert_eq!(
        host.answered_unhandled()?,
        (
            vec![Answer::Unhandled],
            vec![Heard::Key("container", f11), Heard::Key("root", f11)]
        )
    );
    Ok(())
}

#[test]
fn unhandled_text_bubbles_from_the_parent_of_the_graft_to_the_root() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    assert_eq!(host.input([InputEvent::Text("x".to_owned())]), []);
    let x = Shortcut::key(Key::Character('x'));
    assert_eq!(
        host.answered_unhandled()?,
        (
            vec![Answer::Unhandled],
            vec![
                Heard::Text("container", "x".to_owned()),
                Heard::Key("container", x),
                Heard::Text("root", "x".to_owned()),
                Heard::Key("root", x),
            ]
        )
    );
    Ok(())
}

#[test]
fn an_unhandled_tab_moves_the_host_focus_out_of_the_graft() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    assert_eq!(host.input([TAB]), []);
    assert!(host.view.tagged_state(&"graft")?.focus.focused);
    let tab = Shortcut::key(Key::Tab);
    assert_eq!(
        host.answered_unhandled()?,
        (
            vec![Answer::Handled],
            vec![Heard::Key("container", tab), Heard::Key("root", tab)]
        )
    );
    advance(&mut host.scene, &mut host.view, HOST_SIZE, 16)?;
    assert!(!host.view.tagged_state(&"graft")?.focus.focused);
    Ok(())
}

#[test]
fn a_wheel_over_the_graft_reaches_it_in_its_own_coordinates_and_bubbles_once_unhandled()
-> TestResult {
    let mut host = Host::composed()?;
    let heard = host.input([InputEvent::Scroll {
        at: at_graft(30.0, 40.0),
        delta: WHEEL,
    }]);
    assert_eq!(heard, []);
    let wheel = InputEvent::Scroll {
        at: local(30.0, 40.0),
        delta: WHEEL,
    };
    assert_eq!(answerable(&host.inbox), [(wheel, true)]);
    let heard = host.input([InputEvent::Scroll {
        at: at_graft(30.0, 40.0),
        delta: WHEEL,
    }]);
    assert_eq!(heard, []);
    assert_eq!(
        host.answered_unhandled()?,
        (
            vec![Answer::Handled],
            vec![Heard::Wheel("container", WHEEL.y)]
        )
    );
    Ok(())
}

#[test]
fn an_unhandled_context_request_runs_the_nearest_host_context_handler() -> TestResult {
    let mut host = Host::composed()?;
    let at = at_graft(12.0, 8.0);
    assert_eq!(host.input([InputEvent::Context(at)]), []);
    assert_eq!(
        answerable(&host.inbox),
        [
            (InputEvent::Context(local(12.0, 8.0)), true),
            (InputEvent::WindowFocus(true), false),
        ]
    );
    assert!(host.view.tagged_state(&"graft")?.focus.focused);
    assert_eq!(host.input([InputEvent::Context(at)]), []);
    assert_eq!(
        host.answered_unhandled()?,
        (vec![Answer::Handled], vec![Heard::Context("container", at)])
    );
    Ok(())
}

#[test]
fn pointer_and_touch_streams_reach_the_graft_in_its_own_coordinates_without_tickets() -> TestResult
{
    let mut host = Host::composed()?;
    let heard = host.input([
        InputEvent::Press(at_graft(5.0, 7.0)),
        InputEvent::Move(at_graft(250.0, -10.0)),
        InputEvent::Release(at_graft(250.0, -10.0)),
        InputEvent::TouchDown(finger(3, at_graft(1.0, 2.0))),
        InputEvent::TouchMove(finger(3, at_graft(3.0, 4.0))),
        InputEvent::TouchUp(finger(3, at_graft(3.0, 4.0))),
    ]);
    assert_eq!(heard, []);
    assert_eq!(
        answerable(&host.inbox),
        [
            (InputEvent::Press(local(5.0, 7.0)), false),
            (InputEvent::WindowFocus(true), false),
            (InputEvent::Move(local(250.0, -10.0)), false),
            (InputEvent::Release(local(250.0, -10.0)), false),
            (InputEvent::Leave, false),
            (InputEvent::TouchDown(finger(3, local(1.0, 2.0))), false),
            (InputEvent::TouchMove(finger(3, local(3.0, 4.0))), false),
            (InputEvent::TouchUp(finger(3, local(3.0, 4.0))), false),
        ]
    );
    Ok(())
}

#[test]
fn a_hovering_pointer_reaches_the_graft_while_over_it_and_leaves_it_once_outside() -> TestResult {
    let mut host = Host::composed()?;
    let heard = host.input([
        InputEvent::Move(at_graft(10.0, 10.0)),
        InputEvent::Move(at_graft(11.0, 12.0)),
        InputEvent::Move(at_graft(-10.0, -10.0)),
    ]);
    assert_eq!(heard, []);
    assert_eq!(
        delivered(&host.inbox),
        [
            InputEvent::Move(local(10.0, 10.0)),
            InputEvent::Move(local(11.0, 12.0)),
            InputEvent::Leave,
        ]
    );
    Ok(())
}

#[test]
fn a_block_that_starts_mid_gesture_cancels_the_pointer_or_touch_at_the_graft() -> TestResult {
    let mut host = Host::composed()?;
    assert_eq!(host.input([InputEvent::Press(at_graft(5.0, 5.0))]), []);
    host.shielded(Shield::Blocking(InputKind::Pointer))?;
    assert_eq!(
        delivered(&host.inbox),
        [
            InputEvent::Press(local(5.0, 5.0)),
            InputEvent::WindowFocus(true),
            InputEvent::CancelPointer,
            InputEvent::Leave,
        ]
    );
    host.shielded(Shield::Passing)?;
    assert_eq!(delivered(&host.inbox), [InputEvent::Move(local(5.0, 5.0))]);
    let touched = host.input([InputEvent::TouchDown(finger(2, at_graft(6.0, 6.0)))]);
    assert_eq!(touched, []);
    host.shielded(Shield::Blocking(InputKind::Touch))?;
    assert_eq!(
        delivered(&host.inbox),
        [
            InputEvent::TouchDown(finger(2, local(6.0, 6.0))),
            InputEvent::TouchCancel(touch(2)),
        ]
    );
    Ok(())
}

#[test]
fn a_scaled_graft_receives_points_in_its_laid_out_coordinates() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let (inbox, input) = inbox();
    let twice = Positive::try_new(2.0)?;
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let graft = Modifier::new().tag("graft").visual_scale(twice);
        let size = Size::new(100.dp(), 50.dp());
        ui.layout(Axis::Vertical, Modifier::new().padding(80.dp()), |ui| {
            ui.graft(namespace, size, Rc::clone(&input), graft);
        });
    });
    advance(&mut scene, &mut view, HOST_SIZE, 0)?;
    let shown = view.tagged_bounds(&"graft")?;
    assert_eq!(shown.size(), Size::new(200.dp(), 100.dp()));
    let pressed = Point::new(shown.x + 20.dp(), shown.y + 40.dp());
    press_and_release_at(&mut view, pressed);
    assert_eq!(
        delivered(&inbox),
        [
            InputEvent::WindowFocus(false),
            InputEvent::Press(local(10.0, 20.0)),
            InputEvent::WindowFocus(true),
            InputEvent::Release(local(10.0, 20.0)),
        ]
    );
    Ok(())
}

#[test]
fn neither_the_press_nor_the_release_of_a_shortcut_the_root_intercepts_reaches_the_graft()
-> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    let heard = host.input([
        InputEvent::Shortcut(CONTROL_Q),
        InputEvent::KeyRelease(Key::Character('q')),
        InputEvent::Shortcut(CONTROL_W),
        InputEvent::KeyRelease(Key::Character('w')),
    ]);
    assert_eq!(heard, [Heard::Intercepted(CONTROL_Q)]);
    assert_eq!(
        answerable(&host.inbox),
        [
            (InputEvent::Shortcut(CONTROL_W), true),
            (InputEvent::KeyRelease(Key::Character('w')), false),
        ]
    );
    Ok(())
}

#[test]
fn a_key_held_at_the_graft_is_let_go_by_a_focus_loss_and_its_late_release_stays_out() -> TestResult
{
    let mut host = Host::composed()?;
    host.focus_graft()?;
    assert_eq!(host.input([SPACE]), []);
    assert_eq!(answerable(&host.inbox), [(SPACE, true)]);
    host.shielded(Shield::Stopping)?;
    assert_eq!(
        delivered(&host.inbox),
        [InputEvent::Leave, InputEvent::WindowFocus(false)]
    );
    assert_eq!(host.input([InputEvent::KeyRelease(Key::Space)]), []);
    assert_eq!(delivered(&host.inbox), []);
    Ok(())
}

#[test]
fn the_focused_graft_follows_window_focus_and_held_modifiers() -> TestResult {
    let mut host = Host::composed()?;
    assert_eq!(host.input([InputEvent::Modifiers(SHIFT_HELD)]), []);
    assert_eq!(delivered(&host.inbox), [InputEvent::Modifiers(SHIFT_HELD)]);
    assert_eq!(
        host.input([
            InputEvent::WindowFocus(false),
            InputEvent::WindowFocus(true)
        ]),
        []
    );
    assert_eq!(delivered(&host.inbox), []);
    host.focus_graft()?;
    assert_eq!(host.input([InputEvent::WindowFocus(false)]), []);
    assert_eq!(
        delivered(&host.inbox),
        [InputEvent::Leave, InputEvent::WindowFocus(false)]
    );
    assert_eq!(host.input([InputEvent::WindowFocus(true)]), []);
    assert_eq!(delivered(&host.inbox), [InputEvent::WindowFocus(true)]);
    host.shielded(Shield::Stopping)?;
    assert_eq!(delivered(&host.inbox), [InputEvent::WindowFocus(false)]);
    assert_eq!(
        host.input([InputEvent::Modifiers(InputModifiers::default())]),
        []
    );
    assert_eq!(delivered(&host.inbox), []);
    host.shielded(Shield::Passing)?;
    assert_eq!(
        delivered(&host.inbox),
        [
            InputEvent::WindowFocus(true),
            InputEvent::Modifiers(InputModifiers::default()),
        ]
    );
    Ok(())
}

#[test]
fn an_unhandled_tab_tells_the_graft_its_focus_left() -> TestResult {
    let mut host = Host::composed()?;
    host.focus_graft()?;
    assert_eq!(host.input([TAB]), []);
    assert_eq!(host.answered_unhandled()?.0, [Answer::Handled]);
    assert_eq!(delivered(&host.inbox), [InputEvent::WindowFocus(false)]);
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::scroll::ScrollState;
use crate::style::HoverState;
use crate::ui::{DragPhase, InputFilter, InputKind, InputPropagation};

#[path = "input_propagation/gestures.rs"]
mod gestures;
#[path = "input_propagation/key_and_text.rs"]
mod key_and_text;
#[path = "input_propagation/modals.rs"]
mod modals;
#[path = "input_propagation/shielded.rs"]
mod shielded;
#[path = "input_propagation/text_sessions.rs"]
mod text_sessions;
#[path = "input_propagation/unrouted.rs"]
mod unrouted;
#[path = "input_propagation/window_regions.rs"]
mod window_regions;

#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Shortcut(Shortcut),
    Key(Key),
    Text(String),
    Press,
    TouchDown,
    Scroll,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
enum Heard {
    Intercepted(&'static str, Seen),
    Key(&'static str, Shortcut),
    Text(&'static str, String),
    Activated(&'static str),
    Wheel(&'static str, Dp),
    Dragged(&'static str, DragPhase),
}

const CONTROL_W: Shortcut = Shortcut::control(Key::Character('w'));
const CONTROL_Q: Shortcut = Shortcut::control(Key::Character('q'));
const ENTER: InputEvent = InputEvent::Key {
    key: Key::Enter,
    shift: false,
};
const WHEEL: Dp = Dp::new(24.0);

fn seen(input: &InputEvent) -> Seen {
    match input {
        InputEvent::Shortcut(shortcut) => Seen::Shortcut(*shortcut),
        InputEvent::Key { key, .. } => Seen::Key(*key),
        InputEvent::Text(text) => Seen::Text(text.clone()),
        InputEvent::Press(_) => Seen::Press,
        InputEvent::TouchDown(_) => Seen::TouchDown,
        InputEvent::Scroll { .. } => Seen::Scroll,
        _ => Seen::Other,
    }
}

fn listening(node: &'static str, heard: &State<Vec<Heard>>) -> Modifier {
    let (keys, texts, activations, wheels) =
        (heard.clone(), heard.clone(), heard.clone(), heard.clone());
    Modifier::new()
        .tag(node)
        .on_key(move |shortcut| {
            keys.update(|heard| heard.push(Heard::Key(node, shortcut)));
            false
        })
        .on_text(move |text| {
            texts.update(|heard| heard.push(Heard::Text(node, text.to_owned())));
            false
        })
        .on_activate(move |_| activations.update(|heard| heard.push(Heard::Activated(node))))
        .on_scroll(move |delta| wheels.update(|heard| heard.push(Heard::Wheel(node, delta))))
}

fn intercepting(
    node: &'static str,
    heard: &State<Vec<Heard>>,
    claims: fn(&InputEvent) -> bool,
) -> InputFilter {
    let heard = heard.clone();
    InputFilter::default().intercept(move |input| {
        heard.update(|heard| heard.push(Heard::Intercepted(node, seen(input))));
        claims(input)
    })
}

fn claims_nothing(_: &InputEvent) -> bool {
    false
}

type Propagation = Option<fn(&State<Vec<Heard>>) -> InputPropagation>;

struct Nested {
    view: View,
    scene: Scene,
    heard: State<Vec<Heard>>,
}

impl Nested {
    fn composed(root: Propagation, container: Propagation) -> Result<Self, TestError> {
        let heard = State::new(Vec::new());
        let hearing = heard.clone();
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let propagated = |node, propagation: Propagation| {
                let modifier = listening(node, &hearing);
                match propagation {
                    Some(propagation) => modifier.input_propagation(propagation(&hearing)),
                    None => modifier,
                }
            };
            let root = propagated("root", root).size(300.dp(), 200.dp());
            let container = propagated("container", container).size(200.dp(), 100.dp());
            let child = listening("child", &hearing).size(100.dp(), 40.dp());
            ui.layout(Axis::Vertical, root, |ui| {
                ui.layout(Axis::Vertical, container, |ui| {
                    ui.spacer(100.dp(), 40.dp(), child);
                });
            });
        });
        let mut scene = Scene::default();
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        Ok(Self { view, scene, heard })
    }

    fn focus_child_by_keyboard(&mut self) -> TestResult {
        for _ in 0..3 {
            self.view.input(TAB);
        }
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)?;
        assert!(self.view.tagged_state(&"child")?.focus.focused);
        self.heard.set(Vec::new());
        Ok(())
    }

    fn input(&mut self, inputs: impl IntoIterator<Item = InputEvent>) -> Vec<Heard> {
        for input in inputs {
            self.view.input(input);
        }
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }

    fn wheel_child(&mut self) -> Result<Vec<Heard>, TestError> {
        let at = self.view.tagged_center(&"child")?;
        Ok(self.input([InputEvent::Scroll {
            at,
            delta: Point::new(Dp::ZERO, WHEEL),
        }]))
    }

    fn press_child_by_pointer(&mut self) -> Result<Vec<Heard>, TestError> {
        let at = self.view.tagged_center(&"child")?;
        Ok(self.input([InputEvent::Press(at), InputEvent::Release(at)]))
    }

    fn press_child_by_touch(&mut self) -> Result<Vec<Heard>, TestError> {
        let at = self.view.tagged_center(&"child")?;
        Ok(self.input([
            InputEvent::TouchDown(finger(1, at)),
            InputEvent::TouchUp(finger(1, at)),
        ]))
    }

    fn typed_everywhere(&mut self) -> Result<Vec<Vec<Heard>>, TestError> {
        self.focus_child_by_keyboard()?;
        Ok(vec![
            self.input([InputEvent::Shortcut(CONTROL_Q)]),
            self.input([InputEvent::Text("x".to_owned())]),
            self.wheel_child()?,
            self.press_child_by_pointer()?,
            self.press_child_by_touch()?,
        ])
    }
}

fn passing(_: &State<Vec<Heard>>) -> InputPropagation {
    InputPropagation::default()
}

fn stopping(_: &State<Vec<Heard>>) -> InputPropagation {
    InputPropagation::Stop
}

fn blocking(kind: InputKind) -> InputPropagation {
    InputPropagation::Pass(InputFilter::default().block(kind))
}

fn blocking_pointer(_: &State<Vec<Heard>>) -> InputPropagation {
    blocking(InputKind::Pointer)
}

fn blocking_touch(_: &State<Vec<Heard>>) -> InputPropagation {
    blocking(InputKind::Touch)
}

fn x_typed_at(node: &'static str) -> [Heard; 2] {
    [
        Heard::Text(node, "x".to_owned()),
        Heard::Key(node, Shortcut::key(Key::Character('x'))),
    ]
}

#[test]
fn a_default_pass_without_a_filter_routes_like_a_node_without_propagation() -> TestResult {
    let plain = Nested::composed(None, None)?.typed_everywhere()?;
    let passed = Nested::composed(Some(passing), Some(passing))?.typed_everywhere()?;
    assert_eq!(passed, plain);
    let typed = [
        x_typed_at("child"),
        x_typed_at("container"),
        x_typed_at("root"),
    ]
    .concat();
    assert_eq!(
        plain,
        [
            vec![
                Heard::Key("child", CONTROL_Q),
                Heard::Key("container", CONTROL_Q),
                Heard::Key("root", CONTROL_Q),
            ],
            typed,
            vec![Heard::Wheel("child", WHEEL)],
            vec![Heard::Activated("child")],
            vec![Heard::Activated("child")],
        ]
    );
    Ok(())
}

#[test]
fn a_stopping_container_takes_every_input_its_focused_or_hit_child_would_see() -> TestResult {
    let mut nested = Nested::composed(None, Some(stopping))?;
    let heard = nested.typed_everywhere()?;
    let typed = [x_typed_at("container"), x_typed_at("root")].concat();
    assert_eq!(
        heard,
        [
            vec![
                Heard::Key("container", CONTROL_Q),
                Heard::Key("root", CONTROL_Q),
            ],
            typed,
            vec![Heard::Wheel("container", WHEEL)],
            vec![Heard::Activated("container")],
            vec![Heard::Activated("container")],
        ]
    );
    assert!(nested.view.tagged_state(&"container")?.focus.focused);
    assert!(!nested.view.tagged_state(&"child")?.focus.focused);
    Ok(())
}

#[test]
fn a_stopping_container_is_hovered_in_place_of_its_child() -> TestResult {
    let mut nested = Nested::composed(None, Some(stopping))?;
    let at = nested.view.tagged_center(&"child")?;
    nested.view.input(InputEvent::Move(at));
    let hover = |tag| Ok::<_, TestError>(nested.view.tagged_state(&tag)?.pointer.hover);
    assert_eq!(hover("container")?, HoverState::OverNode);
    assert_eq!(hover("child")?, HoverState::Elsewhere);
    Ok(())
}

#[test]
fn blocking_the_pointer_leaves_touch_to_the_child() -> TestResult {
    let mut nested = Nested::composed(None, Some(blocking_pointer))?;
    assert_eq!(
        nested.press_child_by_pointer()?,
        [Heard::Activated("container")]
    );
    assert_eq!(nested.press_child_by_touch()?, [Heard::Activated("child")]);
    Ok(())
}

#[test]
fn blocking_touch_leaves_the_pointer_to_the_child() -> TestResult {
    let mut nested = Nested::composed(None, Some(blocking_touch))?;
    assert_eq!(
        nested.press_child_by_touch()?,
        [Heard::Activated("container")]
    );
    assert_eq!(
        nested.press_child_by_pointer()?,
        [Heard::Activated("child")]
    );
    Ok(())
}

#[test]
fn nested_intercepts_run_from_the_root_down_before_the_target_bubbles() -> TestResult {
    fn root_claims_f4(heard: &State<Vec<Heard>>) -> InputPropagation {
        let claims = |input: &InputEvent| matches!(input, InputEvent::Key { key: Key::F4, .. });
        InputPropagation::Pass(intercepting("root", heard, claims))
    }
    fn container_claims_f5(heard: &State<Vec<Heard>>) -> InputPropagation {
        let claims = |input: &InputEvent| matches!(input, InputEvent::Key { key: Key::F5, .. });
        InputPropagation::Pass(intercepting("container", heard, claims))
    }
    let key = |key| InputEvent::Key { key, shift: false };
    let mut nested = Nested::composed(Some(root_claims_f4), Some(container_claims_f5))?;
    nested.focus_child_by_keyboard()?;
    assert_eq!(
        nested.input([key(Key::F6)]),
        [
            Heard::Intercepted("root", Seen::Key(Key::F6)),
            Heard::Intercepted("container", Seen::Key(Key::F6)),
            Heard::Key("child", Shortcut::key(Key::F6)),
            Heard::Key("container", Shortcut::key(Key::F6)),
            Heard::Key("root", Shortcut::key(Key::F6)),
        ]
    );
    assert_eq!(
        nested.input([key(Key::F5)]),
        [
            Heard::Intercepted("root", Seen::Key(Key::F5)),
            Heard::Intercepted("container", Seen::Key(Key::F5)),
        ]
    );
    assert_eq!(
        nested.input([key(Key::F4)]),
        [Heard::Intercepted("root", Seen::Key(Key::F4))]
    );
    Ok(())
}

#[test]
fn intercepts_on_the_path_see_pointer_and_wheel_input_too() -> TestResult {
    fn observing(heard: &State<Vec<Heard>>) -> InputPropagation {
        InputPropagation::Pass(intercepting("root", heard, claims_nothing))
    }
    fn claiming(heard: &State<Vec<Heard>>) -> InputPropagation {
        InputPropagation::Pass(intercepting("root", heard, |_| true))
    }
    let mut observed = Nested::composed(Some(observing), None)?;
    assert_eq!(
        observed.press_child_by_pointer()?,
        [
            Heard::Intercepted("root", Seen::Press),
            Heard::Activated("child")
        ]
    );
    assert_eq!(
        observed.wheel_child()?,
        [
            Heard::Intercepted("root", Seen::Scroll),
            Heard::Wheel("child", WHEEL)
        ]
    );
    let mut claimed = Nested::composed(Some(claiming), None)?;
    assert_eq!(
        claimed.press_child_by_touch()?,
        [Heard::Intercepted("root", Seen::TouchDown)]
    );
    assert_eq!(
        claimed.wheel_child()?,
        [Heard::Intercepted("root", Seen::Scroll)]
    );
    Ok(())
}

#[test]
fn a_scroll_container_blocking_wheels_scrolls_itself_and_lets_keys_and_presses_through()
-> TestResult {
    let heard = State::new(Vec::new());
    let scroll = ScrollState::new(Axis::Vertical);
    let (hearing, scrolled) = (heard.clone(), scroll.clone());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let blocked = InputFilter::default().block(InputKind::Scroll);
        let list = Modifier::new()
            .height(60.dp())
            .input_propagation(InputPropagation::Pass(blocked));
        let child = listening("child", &hearing);
        ui.scroll(scrolled.clone(), list, |ui| {
            ui.spacer(80.dp(), 30.dp(), child);
            ui.spacer(80.dp(), 120.dp(), Modifier::new());
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let at = view.tagged_center(&"child")?;
    press_and_release_at(&mut view, at);
    view.input(InputEvent::Shortcut(CONTROL_Q));
    view.input(InputEvent::Scroll {
        at,
        delta: Point::new(Dp::ZERO, WHEEL),
    });
    assert_eq!(
        heard.get(),
        [Heard::Activated("child"), Heard::Key("child", CONTROL_Q)]
    );
    assert_eq!(scroll.offset(), WHEEL);
    Ok(())
}

#[test]
fn a_root_intercept_claims_control_w_before_the_focused_field_and_lets_other_keys_reach_it()
-> TestResult {
    let heard = State::new(Vec::new());
    let value = State::new(String::new());
    let (hearing, field_value) = (heard.clone(), value.clone());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let claims = |input: &InputEvent| *input == InputEvent::Shortcut(CONTROL_W);
        let root = Modifier::new()
            .input_propagation(InputPropagation::Pass(intercepting(
                "root", &hearing, claims,
            )))
            .on_key({
                let heard = hearing.clone();
                move |shortcut| {
                    heard.update(|heard| heard.push(Heard::Key("root", shortcut)));
                    false
                }
            });
        let field = Modifier::new().tag("field").then(sized()).on_key({
            let heard = hearing.clone();
            move |shortcut| {
                heard.update(|heard| heard.push(Heard::Key("field", shortcut)));
                false
            }
        });
        let changed = field_value.clone();
        ui.layout(Axis::Vertical, root, |ui| {
            ui.text_area(
                field_value.get(),
                TextFieldOptions::default(),
                field,
                move |text| changed.set(text),
            );
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    press_and_release(&mut view, &"field")?;
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    heard.set(Vec::new());
    let mut typed = |input: InputEvent| -> Result<Vec<Heard>, TestError> {
        view.input(input);
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        let typed = heard.get();
        heard.set(Vec::new());
        Ok(typed)
    };
    assert_eq!(
        typed(InputEvent::Shortcut(CONTROL_W))?,
        [Heard::Intercepted("root", Seen::Shortcut(CONTROL_W))]
    );
    assert_eq!(
        typed(InputEvent::Text("a".to_owned()))?,
        [Heard::Intercepted("root", Seen::Text("a".to_owned()))]
    );
    assert_eq!(
        typed(ENTER)?,
        [
            Heard::Intercepted("root", Seen::Key(Key::Enter)),
            Heard::Key("field", Shortcut::key(Key::Enter)),
            Heard::Key("root", Shortcut::key(Key::Enter)),
        ]
    );
    assert_eq!(
        typed(InputEvent::Shortcut(CONTROL_Q))?,
        [
            Heard::Intercepted("root", Seen::Shortcut(CONTROL_Q)),
            Heard::Key("field", CONTROL_Q),
            Heard::Key("root", CONTROL_Q),
        ]
    );
    assert_eq!(value.get(), "a\n");
    Ok(())
}

#[test]
fn a_node_stopping_the_pointer_hides_the_cursors_beneath_it() -> TestResult {
    let stopped = State::new(false);
    let stopping = stopped.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let propagation = if stopping.get() {
            InputPropagation::Stop
        } else {
            InputPropagation::default()
        };
        let container = Modifier::new()
            .size(200.dp(), 100.dp())
            .on_activate(|_| {})
            .cursor(Cursor::Default)
            .input_propagation(propagation);
        ui.layout(Axis::Vertical, container, |ui| {
            ui.spacer(
                100.dp(),
                40.dp(),
                Modifier::new()
                    .tag("handled")
                    .on_activate(|_| {})
                    .cursor(Cursor::Text),
            );
            ui.spacer(
                100.dp(),
                40.dp(),
                Modifier::new().tag("passive").cursor(Cursor::Text),
            );
        });
    });
    let mut scene = Scene::default();
    let mut cursors_over = |view: &mut View| -> Result<[ShownCursor; 2], TestError> {
        advance(&mut scene, view, WINDOW_SIZE, 0)?;
        let mut cursor_over = |tag: &'static str| -> Result<ShownCursor, TestError> {
            view.input(InputEvent::Move(view.tagged_center(&tag)?));
            Ok(view.cursor())
        };
        Ok([cursor_over("handled")?, cursor_over("passive")?])
    };
    assert_eq!(
        cursors_over(&mut view)?,
        [Cursor::Text, Cursor::Text].map(ShownCursor::Own)
    );
    stopped.set(true);
    assert_eq!(
        cursors_over(&mut view)?,
        [Cursor::Default, Cursor::Default].map(ShownCursor::Own)
    );
    Ok(())
}

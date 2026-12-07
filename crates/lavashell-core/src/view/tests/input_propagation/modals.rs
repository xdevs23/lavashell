// SPDX-License-Identifier: GPL-3.0-only
use super::shielded::Shield;
use super::*;
use crate::style::FocusState;

struct OpenModal {
    view: View,
    heard: State<Vec<Heard>>,
    shield: State<Shield>,
}

fn claims_control_q(input: &InputEvent) -> bool {
    *input == InputEvent::Shortcut(CONTROL_Q)
}

impl OpenModal {
    fn composed() -> Result<Self, TestError> {
        let (heard, shield) = (State::new(Vec::new()), State::new(Shield::Open));
        let (hearing, shielding) = (heard.clone(), shield.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let filter = intercepting("root", &hearing, claims_control_q);
            let root = (listening("root", &hearing).size(300.dp(), 200.dp()))
                .input_propagation(InputPropagation::Pass(filter));
            let container = (listening("container", &hearing).size(200.dp(), 100.dp()))
                .input_propagation(shielding.get().propagation());
            ui.layout(Axis::Vertical, root, |ui| {
                ui.layout(Axis::Vertical, container, |ui| {
                    ui.layout(Axis::Vertical, Modifier::new().modal(), |ui| {
                        ui.spacer(100.dp(), 40.dp(), listening("child", &hearing));
                        ui.spacer(100.dp(), 40.dp(), listening("sibling", &hearing));
                    });
                });
            });
        });
        advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
        Ok(Self {
            view,
            heard,
            shield,
        })
    }

    fn input(&mut self, inputs: impl IntoIterator<Item = InputEvent>) -> Vec<Heard> {
        for input in inputs {
            self.view.input(input);
        }
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> Vec<Heard> {
        self.input([InputEvent::Shortcut(shortcut)])
    }

    fn press_child(&mut self) -> Result<Vec<Heard>, TestError> {
        let at = self.view.tagged_center(&"child")?;
        Ok(self.input([InputEvent::Press(at), InputEvent::Release(at)]))
    }

    fn child_focus(&self) -> Result<FocusState, TestError> {
        Ok(self.view.tagged_state(&"child")?.focus)
    }
}

fn intercepted(shortcut: Shortcut) -> Heard {
    Heard::Intercepted("root", Seen::Shortcut(shortcut))
}

#[test]
fn a_root_intercept_above_an_open_modal_sees_input_into_it_with_or_without_focus() -> TestResult {
    let mut modal = OpenModal::composed()?;
    assert!(modal.child_focus()?.focused);
    assert_eq!(modal.shortcut(CONTROL_Q), [intercepted(CONTROL_Q)]);
    assert_eq!(
        modal.shortcut(CONTROL_W),
        [intercepted(CONTROL_W), Heard::Key("child", CONTROL_W)]
    );
    assert_eq!(
        modal.press_child()?,
        [
            Heard::Intercepted("root", Seen::Press),
            Heard::Activated("child")
        ]
    );
    let beside = Point::new(250.dp(), 150.dp());
    assert_eq!(
        modal.input([InputEvent::Press(beside), InputEvent::Release(beside)]),
        []
    );
    assert!(!modal.child_focus()?.focused);
    assert_eq!(modal.shortcut(CONTROL_Q), [intercepted(CONTROL_Q)]);
    assert_eq!(modal.shortcut(CONTROL_W), [intercepted(CONTROL_W)]);
    Ok(())
}

#[test]
fn a_node_stopping_input_above_an_open_modal_shuts_the_modal_off_like_a_disabled_one() -> TestResult
{
    let mut modal = OpenModal::composed()?;
    assert!(modal.child_focus()?.focused);
    assert!(modal.view.text_session().is_some());
    modal.shield.set(Shield::Stopped);
    advance(&mut Scene::default(), &mut modal.view, WINDOW_SIZE, 0)?;
    assert!(modal.child_focus()?.focused);
    assert_eq!(modal.view.text_session(), None);
    assert_eq!(modal.shortcut(CONTROL_W), [intercepted(CONTROL_W)]);
    assert_eq!(
        modal.input([InputEvent::Text("x".to_owned())]),
        [Heard::Intercepted("root", Seen::Text("x".to_owned()))]
    );
    assert_eq!(modal.shortcut(CONTROL_Q), [intercepted(CONTROL_Q)]);
    assert_eq!(
        modal.press_child()?,
        [Heard::Intercepted("root", Seen::Press)]
    );
    assert!(!modal.child_focus()?.focused);
    Ok(())
}

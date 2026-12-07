// SPDX-License-Identifier: GPL-3.0-only
use super::*;

struct Unfocused {
    view: View,
    heard: State<Vec<Heard>>,
    shortcuts: State<u32>,
}

impl Unfocused {
    fn composed(claims: fn(&InputEvent) -> bool) -> Result<Self, TestError> {
        let (heard, shortcuts) = (State::new(Vec::new()), State::new(0));
        let (hearing, counted) = (heard.clone(), shortcuts.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let filter = intercepting("root", &hearing, claims);
            let root = Modifier::new().input_propagation(InputPropagation::Pass(filter));
            ui.layout(Axis::Vertical, root, |ui| {
                let counted = counted.clone();
                ui.on_shortcut(CONTROL_Q, move || counted.update(|count| *count += 1));
                ui.spacer(100.dp(), 40.dp(), listening("first", &hearing));
                ui.spacer(100.dp(), 40.dp(), listening("second", &hearing));
            });
        });
        advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
        Ok(Self {
            view,
            heard,
            shortcuts,
        })
    }

    fn input(&mut self, input: InputEvent) -> Vec<Heard> {
        self.view.input(input);
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }
}

fn claims_control_q(input: &InputEvent) -> bool {
    *input == InputEvent::Shortcut(CONTROL_Q)
}

#[test]
fn a_root_intercept_claims_control_q_while_nothing_has_focus_before_window_shortcuts_run()
-> TestResult {
    let intercepted = [Heard::Intercepted("root", Seen::Shortcut(CONTROL_Q))];
    let mut claimed = Unfocused::composed(claims_control_q)?;
    for tag in ["first", "second"] {
        assert!(!claimed.view.tagged_state(&tag)?.focus.focused);
    }
    assert_eq!(claimed.input(InputEvent::Shortcut(CONTROL_Q)), intercepted);
    assert_eq!(claimed.shortcuts.get(), 0);
    let mut observed = Unfocused::composed(claims_nothing)?;
    assert_eq!(observed.input(InputEvent::Shortcut(CONTROL_Q)), intercepted);
    assert_eq!(observed.shortcuts.get(), 1);
    Ok(())
}

#[test]
fn unfocused_text_and_keys_pass_the_root_intercept_and_reach_no_node() -> TestResult {
    let mut observed = Unfocused::composed(claims_nothing)?;
    assert_eq!(
        observed.input(InputEvent::Text("x".to_owned())),
        [Heard::Intercepted("root", Seen::Text("x".to_owned()))]
    );
    assert_eq!(
        observed.input(ENTER),
        [Heard::Intercepted("root", Seen::Key(Key::Enter))]
    );
    Ok(())
}

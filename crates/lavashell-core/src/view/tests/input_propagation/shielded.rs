// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::style::FocusState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shield {
    Open,
    Stopped,
    Blocking(InputKind),
}

impl Shield {
    pub(super) fn propagation(self) -> InputPropagation {
        match self {
            Self::Open => InputPropagation::default(),
            Self::Stopped => InputPropagation::Stop,
            Self::Blocking(kind) => blocking(kind),
        }
    }
}

pub(super) struct Shielded {
    pub view: View,
    pub scene: Scene,
    pub heard: State<Vec<Heard>>,
    pub shield: State<Shield>,
}

impl Shielded {
    pub fn composed(
        child: impl Fn(&mut Ui, &State<Vec<Heard>>) + 'static,
    ) -> Result<Self, TestError> {
        let (heard, shield) = (State::new(Vec::new()), State::new(Shield::Open));
        let (hearing, shielding) = (heard.clone(), shield.clone());
        let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
            let container = (listening("container", &hearing).size(300.dp(), 100.dp()))
                .input_propagation(shielding.get().propagation());
            ui.layout(Axis::Vertical, container, |ui| child(ui, &hearing));
        });
        let mut scene = Scene::default();
        advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
        Ok(Self {
            view,
            scene,
            heard,
            shield,
        })
    }

    pub fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)
    }

    pub fn shield(&mut self, shield: Shield) -> TestResult {
        self.shield.set(shield);
        self.frame()?;
        self.heard.set(Vec::new());
        Ok(())
    }

    pub fn input(
        &mut self,
        inputs: impl IntoIterator<Item = InputEvent>,
    ) -> Result<Vec<Heard>, TestError> {
        for input in inputs {
            self.view.input(input);
        }
        self.frame()?;
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        Ok(heard)
    }
}

pub(super) struct ShieldedField {
    pub shielded: Shielded,
    pub value: State<String>,
}

impl ShieldedField {
    pub fn focused_with(typed: &str) -> Result<Self, TestError> {
        let value = State::new(String::new());
        let field_value = value.clone();
        let mut shielded = Shielded::composed(move |ui, _| {
            let changed = field_value.clone();
            ui.text_input(
                field_value.get(),
                TextFieldOptions::default(),
                Modifier::new().tag("field").then(sized()),
                move |typed| changed.set(typed),
            );
        })?;
        press_and_release(&mut shielded.view, &"field")?;
        assert_eq!(shielded.input([InputEvent::Text(typed.to_owned())])?, []);
        assert_eq!(value.get(), typed);
        Ok(Self { shielded, value })
    }

    pub fn focus(&self) -> Result<FocusState, TestError> {
        Ok(self.shielded.view.tagged_state(&"field")?.focus)
    }
}

pub(super) const SPACE: InputEvent = InputEvent::Key {
    key: Key::Space,
    shift: false,
};

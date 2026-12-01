// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::focus_request::FocusRequests;
use crate::geometry::Axis;

#[derive(Clone)]
pub(super) struct Panels {
    pub search: State<bool>,
    pub sheet: State<bool>,
    pub confirmation: State<bool>,
    pub terminal_shown: State<bool>,
    pub terminal_enabled: State<bool>,
    pub close_sheet_shown: State<bool>,
    pub close_sheet_enabled: State<bool>,
    pub focused_on_close: State<Option<&'static str>>,
    pub focused_while_composing: State<Option<&'static str>>,
}

impl Panels {
    fn new() -> Self {
        Self {
            search: State::new(false),
            sheet: State::new(false),
            confirmation: State::new(false),
            terminal_shown: State::new(true),
            terminal_enabled: State::new(true),
            close_sheet_shown: State::new(true),
            close_sheet_enabled: State::new(true),
            focused_on_close: State::new(None),
            focused_while_composing: State::new(None),
        }
    }
}

pub(super) struct FocusScreen {
    pub view: View,
    pub panels: Panels,
    scene: Scene,
}

impl FocusScreen {
    pub fn shown() -> Result<Self, TestError> {
        let panels = Panels::new();
        let composed = panels.clone();
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            compose_screen(ui, &composed);
        });
        let mut screen = Self {
            view,
            panels,
            scene: Scene::default(),
        };
        screen.frame()?;
        Ok(screen)
    }

    pub fn frame(&mut self) -> Result<(), TestError> {
        advance(&mut self.scene, &mut self.view, WINDOW_SIZE, 0)
    }

    pub fn press(&mut self, tag: &'static str) -> Result<(), TestError> {
        press_and_release(&mut self.view, &tag)
    }

    pub fn request(&self) -> FocusRequests {
        self.view.focus_requests()
    }

    pub fn focused(&self) -> Option<&'static str> {
        let focus = self.view.focus()?;
        let node = self.view.nodes.iter().find(|node| node.id == focus)?;
        node.tag.as_ref()?.get::<&'static str>().copied()
    }

    pub fn ids_of(&self, tag: &'static str) -> Vec<NodeId> {
        (self.view.nodes.iter())
            .filter(|node| node.has_tag(&tag))
            .map(|node| node.id)
            .collect()
    }

    pub fn id_of(&self, tag: &'static str) -> Result<NodeId, TestError> {
        (self.view.nodes.iter())
            .find(|node| node.has_tag(&tag))
            .map(|node| node.id)
            .ok_or_else(|| TestError::NoTag(crate::ui::NodeTag::new(tag)))
    }
}

fn button(ui: &mut Ui, tag: &'static str, modifier: Modifier, mut action: impl FnMut() + 'static) {
    ui.spacer(
        100.dp(),
        30.dp(),
        modifier.tag(tag).on_activate(move |_| action()),
    );
}

fn compose_screen(ui: &mut Ui, panels: &Panels) {
    let requests = ui.focus_requests();
    if let Some(tag) = panels.focused_while_composing.get() {
        requests.focus(tag);
    }
    ui.layout(Axis::Vertical, Modifier::new(), |ui| {
        ui.key("terminal", Modifier::new(), |ui| {
            if panels.terminal_shown.get() {
                let enabled = panels.terminal_enabled.get();
                button(ui, "terminal", Modifier::new().enabled(enabled), || {});
            }
        });
        let sheet = panels.sheet.clone();
        button(ui, "open sheet", Modifier::new(), move || sheet.set(true));
        let (search, opening) = (panels.search.clone(), requests.clone());
        button(ui, "open search", Modifier::new(), move || {
            search.set(true);
            opening.focus("search field");
        });
        let focusing = requests.clone();
        button(ui, "focus terminal", Modifier::new(), move || {
            focusing.focus("terminal");
        });
        button(ui, "plain", Modifier::new().focusable(false), || {});
        button(ui, "disabled", Modifier::new().enabled(false), || {});
        ui.layout(Axis::Horizontal, Modifier::new().enabled(false), |ui| {
            button(ui, "in disabled", Modifier::new(), || {});
        });
        button(ui, "twin", Modifier::new().enabled(false), || {});
        button(ui, "twin", Modifier::new(), || {});
        if panels.search.get() {
            ui.text_input(
                "",
                TextFieldOptions::default(),
                Modifier::new().tag("search field").then(sized()),
                |_| {},
            );
        }
    });
    if panels.sheet.get() {
        compose_sheet(ui, panels, requests);
    }
}

fn compose_sheet(ui: &mut Ui, panels: &Panels, requests: FocusRequests) {
    ui.layout(Axis::Vertical, Modifier::new().modal().tag("sheet"), |ui| {
        button(ui, "sheet button", Modifier::new(), || {});
        ui.key("close sheet", Modifier::new(), |ui| {
            if panels.close_sheet_shown.get() {
                let enabled = Modifier::new().enabled(panels.close_sheet_enabled.get());
                let (sheet, focused) = (panels.sheet.clone(), panels.focused_on_close.clone());
                button(ui, "close sheet", enabled, move || {
                    sheet.set(false);
                    if let Some(tag) = focused.get() {
                        requests.focus(tag);
                    }
                });
            }
        });
        if panels.confirmation.get() {
            ui.layout(Axis::Vertical, Modifier::new().modal(), |ui| {
                button(ui, "confirm", Modifier::new(), || {});
            });
        }
    });
}

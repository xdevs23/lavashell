// SPDX-License-Identifier: GPL-3.0-only
use crate::page::WebPage;
use lavashell_platform::Capability;
use lavashell_web_host::{AriaAction, AriaMutation, DefaultAction, TextareaCommand, TextareaEvent};
use std::collections::BTreeSet;
use std::rc::Rc;
use web_sys::{FocusEvent, KeyboardEvent, Node};

pub struct DomMirrorStart {
    pub page: WebPage,
    pub on_textarea: Rc<dyn Fn(TextareaEvent) -> DefaultAction>,
    pub on_aria_action: Rc<dyn Fn(AriaAction)>,
    pub on_accessibility_active: Rc<dyn Fn(bool)>,
    pub on_key_down: Rc<dyn Fn(&KeyboardEvent)>,
    pub on_key_up: Rc<dyn Fn(&KeyboardEvent)>,
    pub on_focus: Rc<dyn Fn()>,
    pub on_blur: Rc<dyn Fn(&FocusEvent)>,
}

pub trait DomMirror: 'static {
    fn apply_textarea(&mut self, command: TextareaCommand) {
        drop(command);
    }

    fn apply_aria(&mut self, mutation: AriaMutation) {
        drop(mutation);
    }
}

pub struct StartedMirror {
    pub mirror: Box<dyn DomMirror>,
    pub root: Option<Node>,
}

type MirrorFactory = Box<dyn FnOnce(DomMirrorStart) -> StartedMirror>;

#[derive(Default)]
pub struct WebExtensions {
    capabilities: BTreeSet<Capability>,
    mirrors: Vec<MirrorFactory>,
}

impl WebExtensions {
    #[must_use]
    pub fn with_mirror(
        mut self,
        capabilities: impl IntoIterator<Item = Capability>,
        start: impl FnOnce(DomMirrorStart) -> StartedMirror + 'static,
    ) -> Self {
        self.capabilities.extend(capabilities);
        self.mirrors.push(Box::new(start));
        self
    }

    #[must_use]
    pub(crate) fn capabilities(&self) -> BTreeSet<Capability> {
        self.capabilities.clone()
    }

    pub(crate) fn start(self, start: &DomMirrorStart) -> (Vec<Box<dyn DomMirror>>, Vec<Node>) {
        let mut mirrors = Vec::with_capacity(self.mirrors.len());
        let mut roots = Vec::new();
        for factory in self.mirrors {
            let started = factory(DomMirrorStart {
                page: start.page.clone(),
                on_textarea: Rc::clone(&start.on_textarea),
                on_aria_action: Rc::clone(&start.on_aria_action),
                on_accessibility_active: Rc::clone(&start.on_accessibility_active),
                on_key_down: Rc::clone(&start.on_key_down),
                on_key_up: Rc::clone(&start.on_key_up),
                on_focus: Rc::clone(&start.on_focus),
                on_blur: Rc::clone(&start.on_blur),
            });
            mirrors.push(started.mirror);
            if let Some(root) = started.root {
                roots.push(root);
            }
        }
        (mirrors, roots)
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::page::WebPage;
use lavashell_platform::Capability;
use lavashell_web_host::{AriaAction, AriaMutation, DefaultAction, TextareaCommand, TextareaEvent};
use std::collections::BTreeSet;
use std::rc::Rc;
use web_sys::{FocusEvent, KeyboardEvent, Node};

#[derive(Clone)]
pub struct DomMirrorStart {
    pub page: WebPage,
    pub owns_focus: Rc<dyn Fn() -> bool>,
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

    fn update_layout(&mut self) {}
}

pub struct StartedMirror {
    pub mirror: Box<dyn DomMirror>,
    pub root: Option<Node>,
}

pub(crate) struct StartedMirrors {
    pub(crate) mirrors: Vec<Box<dyn DomMirror>>,
    pub(crate) roots: Vec<Node>,
}

type MirrorFactory = Box<dyn FnOnce(DomMirrorStart) -> Result<StartedMirror, WebPlatformError>>;

pub struct WebExtensions {
    capabilities: BTreeSet<Capability>,
    mirrors: Vec<MirrorFactory>,
}

impl WebExtensions {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            capabilities: BTreeSet::new(),
            mirrors: Vec::new(),
        }
    }

    #[must_use]
    pub fn standard() -> Self {
        Self::empty().with_text_input().with_accessibility()
    }

    #[must_use]
    pub fn with_mirror(
        mut self,
        capabilities: impl IntoIterator<Item = Capability>,
        start: impl FnOnce(DomMirrorStart) -> Result<StartedMirror, WebPlatformError> + 'static,
    ) -> Self {
        self.capabilities.extend(capabilities);
        self.mirrors.push(Box::new(start));
        self
    }

    #[must_use]
    pub(crate) fn capabilities(&self) -> BTreeSet<Capability> {
        self.capabilities.clone()
    }

    pub(crate) fn start(self, start: &DomMirrorStart) -> Result<StartedMirrors, WebPlatformError> {
        let mut mirrors = Vec::new();
        let mut roots = Vec::new();
        for factory in self.mirrors {
            let started = factory(start.clone())?;
            mirrors.push(started.mirror);
            if let Some(root) = started.root {
                roots.push(root);
            }
        }
        Ok(StartedMirrors { mirrors, roots })
    }
}

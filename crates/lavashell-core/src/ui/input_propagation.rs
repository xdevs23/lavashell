// SPDX-License-Identifier: GPL-3.0-only
use crate::view::InputEvent;
use lavashell_enum_values::{FlagSet, flag_set};
use std::cell::RefCell;
use std::rc::Rc;

flag_set!(pub enum InputKind in InputKinds { Pointer, Touch, Scroll, Key, Text } pub const ALL;);

pub(crate) type InterceptAction = Rc<RefCell<dyn FnMut(&InputEvent) -> bool>>;

#[derive(Clone, Default)]
#[must_use = "a filter changes routing only when it is given to InputPropagation::Pass"]
pub struct InputFilter {
    blocked: InputKinds,
    intercepts: Vec<InterceptAction>,
}

impl InputFilter {
    pub fn block(self, kind: InputKind) -> Self {
        Self {
            blocked: self.blocked.with(kind),
            ..self
        }
    }

    pub fn intercept(mut self, action: impl FnMut(&InputEvent) -> bool + 'static) -> Self {
        self.intercepts.push(Rc::new(RefCell::new(action)));
        self
    }
}

#[derive(Clone)]
pub enum InputPropagation {
    Stop,
    Pass(InputFilter),
}

impl Default for InputPropagation {
    fn default() -> Self {
        Self::Pass(InputFilter::default())
    }
}

impl InputPropagation {
    pub(crate) fn stops(&self, kind: InputKind) -> bool {
        match self {
            Self::Stop => true,
            Self::Pass(filter) => filter.blocked.contains(kind),
        }
    }

    pub(crate) fn intercepts(&self) -> &[InterceptAction] {
        match self {
            Self::Stop => &[],
            Self::Pass(filter) => &filter.intercepts,
        }
    }
}

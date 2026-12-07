// SPDX-License-Identifier: GPL-3.0-only
use super::{ComposingView, Highlight};
use crate::board::{Board, KeyAt};
use crate::layouts::{Key, Layout, Output, Page, Typed};
use crate::platform_typing_settings::PlatformTypingSettings;
use crate::popup::{MoreKeys, Popup};
use crate::press::{PressSerial, Preview};
use crate::settings::KeyboardSettings;
use crate::shift::{Shift, TypingState};
use lavashell_core::prelude::TextSession;
use std::rc::Rc;

pub(crate) struct Snapshot {
    pub view: ComposingView,
    pub session: TextSession,
    pub settings: Rc<KeyboardSettings>,
    pub platform: Rc<PlatformTypingSettings>,
    pub layouts: Vec<&'static Layout>,
    pub layout: &'static Layout,
    pub page: Page,
    pub shift: Shift,
    pub board: Board,
    pub highlight: Highlight,
    pub popup: Option<Popup>,
    pub previews: Vec<Preview>,
    pub double_tap: bool,
}

impl Snapshot {
    pub fn typing(&self) -> TypingState {
        TypingState {
            shift: self.shift,
            page: self.page,
            double_tap: self.double_tap,
        }
    }

    pub fn key_in(&self, page: Page, at: KeyAt) -> Option<Key> {
        Board::new(self.layout, page, self.shift, &self.layouts).key(at)
    }

    pub fn label_after(&self, before: &[Key], at: KeyAt) -> Option<&'static str> {
        let typing = (before.iter()).fold(self.typing(), |typing, &held| {
            typing.after_release(held, held.typed_text())
        });
        match Board::new(self.layout, self.page, typing.shift, &self.layouts).key(at)? {
            Key::Typed(typed) => Some(typed.output.label),
            _ => None,
        }
    }

    pub fn popup_held_by(&self, serial: PressSerial) -> Option<&Popup> {
        (self.popup.as_ref()).filter(|popup| popup.held_by(serial))
    }

    pub fn more_keys(&self, typed: Typed) -> MoreKeys {
        let others = (self.layouts.iter())
            .filter(|_| self.page == Page::Letters)
            .flat_map(move |layout| layout.variants_of(typed.output.text, self.shift));
        let listed = (typed.more.iter().chain(others))
            .copied()
            .filter(|listed: &Output| !self.layout.has_key(listed.text, self.shift));
        MoreKeys::new(listed)
    }
}

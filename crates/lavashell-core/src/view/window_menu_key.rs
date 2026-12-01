// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use crate::keyboard::{Key, Shortcut};
use crate::window::{WINDOW, WindowRequest};

const CONVENTIONAL_WINDOW_MENU_SHORTCUT: Shortcut = Shortcut {
    key: Key::Space,
    control: false,
    shift: false,
    alt: true,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum WindowMenuKey {
    #[default]
    Up,
    HeldSinceMenuRequest,
}

impl WindowMenuKey {
    pub(super) fn release(&mut self, key: Key) {
        if key == CONVENTIONAL_WINDOW_MENU_SHORTCUT.key {
            *self = Self::Up;
        }
    }
}

impl View {
    pub(super) fn request_window_menu_from_key(&mut self, shortcut: Shortcut) -> bool {
        if shortcut != CONVENTIONAL_WINDOW_MENU_SHORTCUT {
            return false;
        }
        if self.routing.window_menu_key == WindowMenuKey::HeldSinceMenuRequest {
            return true;
        }
        let window = self.root_values.value(&WINDOW).get();
        let requested = (self.window_bounds().zip(window)).is_some_and(|(bounds, window)| {
            (window.request(WindowRequest::ShowMenu(bounds.origin()))).is_ok()
        });
        if requested {
            self.routing.window_menu_key = WindowMenuKey::HeldSinceMenuRequest;
        }
        requested
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use crate::local::{HostLocal, Local};
use crate::window::{WINDOW, WindowHandle};

impl View {
    pub fn provide<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>, value: T) {
        self.root_values.provide(key, value);
    }

    pub fn withdraw<T: Clone + PartialEq + 'static>(&self, local: &'static HostLocal<T>) {
        self.root_values.withdraw(local);
    }

    pub fn provide_window(&self, window: WindowHandle) {
        self.provide(&WINDOW, Some(window));
    }
}

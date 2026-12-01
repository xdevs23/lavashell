// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use crate::local::{HostLocal, Local};
use crate::preferences::{CONTRAST, MOTION, PreferenceValues, REDUCED_TRANSPARENCY, TEXT_SCALING};
use crate::window::{WINDOW, WindowHandle};

impl View {
    pub fn provide<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>, value: T) {
        self.root_values.provide(key, value);
    }

    pub fn withdraw<T: Clone + PartialEq + 'static>(&self, local: &'static HostLocal<T>) {
        self.root_values.withdraw(local);
    }

    pub fn provide_preferences(&self, values: &PreferenceValues) {
        self.provide(&TEXT_SCALING, values.text_scaling.clone());
        self.provide(&MOTION, values.motion);
        self.provide(&REDUCED_TRANSPARENCY, values.reduced_transparency);
        self.provide(&CONTRAST, values.contrast);
    }

    pub fn provide_window(&self, window: WindowHandle) {
        self.provide(&WINDOW, Some(window));
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn provided<T: Clone + PartialEq + 'static>(
        &self,
        local: &'static HostLocal<T>,
    ) -> Option<T> {
        self.root_values.provided(local)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn watch_roots(&self) -> crate::local::fixture::RootsWatch {
        self.root_values.watch()
    }
}

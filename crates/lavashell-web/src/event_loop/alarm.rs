// SPDX-License-Identifier: GPL-3.0-only
use crate::js_exception::JsException;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::Window;

pub(super) struct Alarm {
    window: Window,
    ring: Closure<dyn FnMut()>,
    armed: Rc<Cell<Option<i32>>>,
}

impl Alarm {
    pub(super) fn new(window: &Window, mut ring: impl FnMut() + 'static) -> Self {
        let armed = Rc::new(Cell::new(None));
        let fired = Rc::clone(&armed);
        Self {
            window: window.clone(),
            ring: Closure::new(move || {
                fired.set(None);
                ring();
            }),
            armed,
        }
    }

    pub(super) fn arm_milliseconds(&mut self, milliseconds: i32) -> Result<(), JsException> {
        self.disarm();
        let handle = (self.window)
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                self.ring.as_ref().unchecked_ref(),
                milliseconds,
            )
            .map_err(JsException::from)?;
        self.armed.set(Some(handle));
        Ok(())
    }

    pub(super) fn disarm(&mut self) {
        if let Some(handle) = self.armed.take() {
            self.window.clear_timeout_with_handle(handle);
        }
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        self.disarm();
    }
}

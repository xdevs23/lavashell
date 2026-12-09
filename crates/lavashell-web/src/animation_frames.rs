// SPDX-License-Identifier: GPL-3.0-only
use crate::js_exception::JsException;
use lavashell_error_chain::message_chain;
use lavashell_web_host::DomTimestamp;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::Window;

pub(crate) struct AnimationFrames {
    window: Window,
    show: Closure<dyn FnMut(f64)>,
    requested: Rc<Cell<Option<i32>>>,
}

#[derive(Debug, thiserror::Error)]
#[error("the requested animation frame cannot be cancelled")]
struct CancelFailure(#[source] JsException);

impl AnimationFrames {
    pub(crate) fn new(window: &Window, mut show: impl FnMut(DomTimestamp) + 'static) -> Self {
        let requested = Rc::new(Cell::new(None));
        let shown = Rc::clone(&requested);
        Self {
            window: window.clone(),
            show: Closure::new(move |timestamp: f64| {
                shown.set(None);
                show(DomTimestamp(timestamp));
            }),
            requested,
        }
    }

    pub(crate) fn request(&self) -> Result<(), JsException> {
        if self.requested.get().is_some() {
            return Ok(());
        }
        let handle = (self.window)
            .request_animation_frame(self.show.as_ref().unchecked_ref())
            .map_err(JsException::from)?;
        self.requested.set(Some(handle));
        Ok(())
    }
}

impl Drop for AnimationFrames {
    fn drop(&mut self) {
        let Some(handle) = self.requested.take() else {
            return;
        };
        if let Err(thrown) = self.window.cancel_animation_frame(handle) {
            log::warn!(
                "{}",
                message_chain(CancelFailure(JsException::from(thrown)))
            );
        }
    }
}

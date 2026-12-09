// SPDX-License-Identifier: GPL-3.0-only
use wasm_bindgen::{JsCast, JsValue};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JsException {
    #[error("{name}: {message}")]
    Error { name: String, message: String },
    #[error("the script threw a value that is not an error")]
    NotAnError,
}

impl From<JsValue> for JsException {
    fn from(thrown: JsValue) -> Self {
        thrown
            .dyn_ref::<js_sys::Error>()
            .map_or(Self::NotAnError, |error| Self::Error {
                name: String::from(error.name()),
                message: String::from(error.message()),
            })
    }
}

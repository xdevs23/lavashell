// SPDX-License-Identifier: GPL-3.0-only
use js_sys::{BigInt, Number, TryFromIntError};
use wasm_bindgen::JsValue;

pub(crate) fn script_number(value: u64) -> Result<f64, TryFromIntError> {
    Number::try_from(value).map(f64::from)
}

pub(crate) fn whole_number(number: f64) -> Option<u64> {
    let integer = BigInt::new(&JsValue::from_f64(number)).ok()?;
    u64::try_from(integer).ok()
}

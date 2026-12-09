// SPDX-License-Identifier: GPL-3.0-only
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    GpuError, GpuInternalError, GpuOutOfMemoryError, GpuUncapturedErrorEvent, GpuValidationError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UncapturedErrorKind {
    Validation,
    OutOfMemory,
    Internal,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncapturedError {
    pub kind: UncapturedErrorKind,
    pub message: String,
}

pub(crate) type UncapturedErrorHandler = Closure<dyn FnMut(GpuUncapturedErrorEvent)>;

pub(crate) fn uncaptured_error_handler(
    mut report: impl FnMut(UncapturedError) + 'static,
) -> UncapturedErrorHandler {
    Closure::new(move |event: GpuUncapturedErrorEvent| report(uncaptured_error(&event.error())))
}

fn uncaptured_error(error: &GpuError) -> UncapturedError {
    let kind = if error.is_instance_of::<GpuValidationError>() {
        UncapturedErrorKind::Validation
    } else if error.is_instance_of::<GpuOutOfMemoryError>() {
        UncapturedErrorKind::OutOfMemory
    } else if error.is_instance_of::<GpuInternalError>() {
        UncapturedErrorKind::Internal
    } else {
        UncapturedErrorKind::Unknown
    };
    UncapturedError {
        kind,
        message: error.message(),
    }
}

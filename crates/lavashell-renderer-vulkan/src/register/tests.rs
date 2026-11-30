// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::select_renderer;
use lavashell_store::SelectionError;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::sync::Arc;

struct DisplayWithoutHandle;

impl HasDisplayHandle for DisplayWithoutHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

#[test]
fn the_registered_renderer_is_unavailable_for_a_display_without_a_wayland_handle() {
    let mut registered = Store::default();
    register(&mut registered);

    let display = NativeDisplay::new(DisplayWithoutHandle);
    let outcome = select_renderer(&display, &Arc::new(registered)).err();

    assert!(matches!(
        &outcome,
        Some(SelectionError::NoneAvailable { failures }) if failures.is_empty()
    ));
    assert_eq!(
        outcome.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UseSupportingPlatform)
    );
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::NativeDisplay;
use lavashell_renderer::first_registered_renderer;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};

struct DisplayWithoutHandle;

impl HasDisplayHandle for DisplayWithoutHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

#[test]
fn the_registered_renderer_fails_for_a_display_without_a_wayland_handle() -> Result<(), TestError> {
    let mut store = Store::default();
    register(&mut store);

    let refusal = first_registered_renderer::<NativeDisplay>(&store)
        .ok_or(TestError::Missing("a registered renderer"))?
        .renderer_for(NativeDisplay::new(DisplayWithoutHandle))
        .err();

    assert_eq!(
        refusal.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UseSupportingPlatform)
    );
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_platform::{Platform, RegisteredDisplay, RegisteredDisplayError};

#[test]
fn the_registered_display_looks_up_a_renderer_for_native_displays_in_the_store() {
    let mut store = Store::default();
    register(&mut store);

    assert!(matches!(
        RegisteredDisplay::connect(store),
        Err(RegisteredDisplayError::NoRendererRegistered)
    ));
}

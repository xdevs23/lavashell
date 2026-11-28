// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_platform::{Platform, RegisteredDisplay, RegisteredDisplayError};

#[test]
fn register_adds_the_wayland_display_that_the_registered_display_connects_through() {
    let mut store = Store::default();
    register(&mut store);

    assert!(matches!(
        RegisteredDisplay::connect(store),
        Err(RegisteredDisplayError::Connect(failures)) if failures.len() == 1
    ));
}

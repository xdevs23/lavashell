// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn every_surface_key_differs_from_the_keys_issued_before_it() {
    let issued = [
        SurfaceKey::unique(),
        SurfaceKey::unique(),
        SurfaceKey::unique(),
    ];
    assert_ne!(issued[0], issued[1]);
    assert_ne!(issued[1], issued[2]);
    assert_ne!(issued[0], issued[2]);
}

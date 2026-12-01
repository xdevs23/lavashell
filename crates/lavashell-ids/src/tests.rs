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

#[test]
fn every_external_image_id_differs_from_the_ids_issued_before_it() {
    let issued = [
        ExternalImageId::unique(),
        ExternalImageId::unique(),
        ExternalImageId::unique(),
    ];
    assert_ne!(issued[0], issued[1]);
    assert_ne!(issued[1], issued[2]);
    assert_ne!(issued[0], issued[2]);
}

#[test]
fn a_surface_key_kept_by_a_holder_still_names_its_surface() {
    let key = SurfaceKey::unique();
    let held = key.clone();
    assert_eq!(held, key);
}

#[test]
fn an_external_image_id_kept_by_a_holder_still_names_its_image() {
    let image = ExternalImageId::unique();
    let held = image.clone();
    assert_eq!(held, image);
}

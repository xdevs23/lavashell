// SPDX-License-Identifier: GPL-3.0-only
use super::TextureSlot;
use crate::external_layouts::EXTERNAL_BINDING;

#[test]
fn the_texture_slots_bind_every_number_below_the_external_image_once() {
    let mut bindings: Vec<u32> = TextureSlot::ALL
        .into_iter()
        .map(TextureSlot::binding)
        .collect();
    bindings.sort_unstable();
    assert_eq!(bindings, (0..EXTERNAL_BINDING).collect::<Vec<_>>());
}

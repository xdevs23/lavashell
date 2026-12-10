// SPDX-License-Identifier: GPL-3.0-only
use super::{ShaderResource, TEXTURE_GROUP, TextureSlot};
use std::collections::HashSet;

#[test]
fn the_texture_slots_and_linear_sampler_bind_every_number_of_the_texture_group_below_the_external_image_once()
 {
    let mut bindings: Vec<_> = (TextureSlot::ALL.into_iter())
        .map(|slot| ShaderResource::Texture(slot).binding())
        .chain([ShaderResource::LinearSampler.binding()])
        .collect();
    bindings.sort_unstable_by_key(|binding| binding.binding);
    let external = ShaderResource::ExternalImage.binding();
    assert_eq!(external.group, TEXTURE_GROUP);
    assert!(
        bindings
            .iter()
            .all(|binding| binding.group == TEXTURE_GROUP)
    );
    assert_eq!(
        bindings
            .iter()
            .map(|binding| binding.binding)
            .collect::<Vec<_>>(),
        (0..external.binding).collect::<Vec<_>>()
    );
}

#[test]
fn every_drawn_texture_slot_has_a_binding_of_its_own() {
    let bindings: HashSet<_> = (TextureSlot::ALL.into_iter())
        .map(|slot| ShaderResource::Texture(slot).binding())
        .chain([
            ShaderResource::LinearSampler.binding(),
            ShaderResource::ExternalImage.binding(),
            ShaderResource::ExternalSampler.binding(),
        ])
        .collect();
    assert_eq!(bindings.len(), TextureSlot::ALL.len() + 3);
}

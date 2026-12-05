// SPDX-License-Identifier: GPL-3.0-only
use super::{FRAMES_IN_FLIGHT, FrameSlots, SetCounts};
use crate::blend_route::BlendRoute;
use crate::external_layouts::ExternalSet;
use crate::glyph_pages::AtlasPage;
use crate::pipelines::SetLayouts;
use crate::programs::{Brushing, ExternalBrushing};
use crate::shader_groups::ShaderGroup;
use crate::steps::fixtures::{
    backdrop, blended, composite, copy_of, fades, geometry, reading, reading_its_destination,
    sampling, sight,
};
use crate::steps::{DrawRun, GeometryRun, ImageTexture, Shading};
use crate::test_device::{DeviceTestFailure, open_test_device};
use crate::texture_sets::TextureSet;
use crate::uploaded_images::{ImageKey, ImageLevels};
use lavashell_draw::{
    AtlasFormat, ExternalImageId, ImageHandle, PixelExtent, WorkingImage, WorkingPixel,
};
use lavashell_vulkan::ExternalSampling;
use std::sync::Arc;

mod in_flight_frames;

#[test]
fn every_frame_draws_in_the_least_recently_used_slot_even_when_the_device_finished_every_earlier_frame()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let sets = SetLayouts::new(&device)?;
    let mut slots = FrameSlots::default();
    let mut staged = Vec::new();
    for _frame in 0..2 * FRAMES_IN_FLIGHT {
        slots.reclaim_finished()?;
        let (commands, mut slot) = slots.take(&device, &sets)?;
        staged.push(slot.stage(&device, &[0; 4])?);
        let submitted = commands.record()?.finish()?.submit()?;
        slots.submitted(submitted, slot);
        device.wait_idle()?;
    }
    let (first_round, second_round) = staged.split_at(FRAMES_IN_FLIGHT);
    for (index, buffer) in first_round.iter().enumerate() {
        let earlier = &first_round[..index];
        assert!(!earlier.iter().any(|other| Arc::ptr_eq(other, buffer)));
    }
    for (first, second) in first_round.iter().zip(second_round) {
        assert!(Arc::ptr_eq(first, second));
    }
    Ok(())
}

#[test]
fn a_frame_reserves_a_layer_set_for_every_copy_pass_beside_the_sets_of_its_runs() {
    let steps = [
        copy_of(),
        backdrop(fades([reading(), blended()]), blended()),
        composite(Some(blended()), reading()),
    ];
    let counts = SetCounts::of(&steps);
    let copies = 1 + (2 + 1) + (1 + 1);
    let blended_runs = 1 + 1 + 1;
    assert_eq!(counts.textures[TextureSet::Layer], copies + blended_runs);
    assert_eq!(counts.textures[TextureSet::LayerAndDestination], 2);
}

fn page(index: usize) -> AtlasPage {
    AtlasPage {
        format: AtlasFormat::R8,
        index,
    }
}

fn uploaded_image() -> Result<ImageTexture, DeviceTestFailure> {
    let extent = PixelExtent::new(1, 1)?;
    let pixels = vec![WorkingPixel::new([0.5, 0.25, 0.75, 1.0])?];
    let handle = ImageHandle::new(Arc::new(WorkingImage::from_pixels(extent, pixels)?))
        .ok_or(DeviceTestFailure::ImageIdsUsedUp)?;
    Ok(ImageTexture::Uploaded(ImageKey {
        id: handle.id(),
        levels: ImageLevels::Base,
    }))
}

fn glyphs_on(index: usize) -> DrawRun {
    sampling(
        Shading::Built(Brushing::Glyph, ShaderGroup::full()),
        Some(page(index)),
        None,
    )
}

fn drawn(runs: impl IntoIterator<Item = DrawRun>) -> Vec<GeometryRun> {
    runs.into_iter().map(GeometryRun::Draw).collect()
}

#[test]
fn glyph_runs_reserve_one_set_for_each_atlas_page_they_sample_across_steps() {
    let steps = [
        geometry(drawn([0, 1, 2, 0, 1, 2, 2, 0].map(glyphs_on))),
        geometry(drawn([1, 0, 3].map(glyphs_on))),
    ];
    assert_eq!(SetCounts::of(&steps).textures[TextureSet::Mask], 4);
}

#[test]
fn image_runs_reserve_one_set_for_each_image_and_page_they_sample_together()
-> Result<(), DeviceTestFailure> {
    let [first, second] = [uploaded_image()?, uploaded_image()?];
    let image = |texture: &ImageTexture| {
        sampling(
            Shading::Built(Brushing::Image, ShaderGroup::full()),
            None,
            Some(texture.clone()),
        )
    };
    let glyph_image = |index, texture: &ImageTexture| {
        let shading = Shading::Built(Brushing::GlyphImage, ShaderGroup::full());
        sampling(shading, Some(page(index)), Some(texture.clone()))
    };
    let steps = [geometry(drawn([
        image(&first),
        image(&second),
        image(&first),
        glyph_image(0, &first),
        glyph_image(1, &first),
        glyph_image(0, &first),
        glyph_image(0, &second),
    ]))];
    let counts = SetCounts::of(&steps);
    assert_eq!(counts.textures[TextureSet::Image], 2);
    assert_eq!(counts.textures[TextureSet::MaskAndImage], 3);
    Ok(())
}

#[test]
fn external_runs_reserve_one_set_for_each_external_image_they_sample() {
    let [first, second] = [ExternalImageId::unique(), ExternalImageId::unique()];
    let sampled = ExternalSampling::Rgba;
    let shading = Shading::External(ExternalBrushing::Image, sampled);
    let external = |image: &ExternalImageId| {
        let texture = ImageTexture::External {
            image: image.clone(),
            sampling: sampled,
        };
        sampling(shading, None, Some(texture))
    };
    let steps = [
        geometry(drawn([external(&first), external(&second)])),
        geometry(drawn([external(&first)])),
    ];
    let route = BlendRoute::SingleSource(lavashell_draw::BlendMode::SrcOver);
    let set = ExternalSet::of((ExternalBrushing::Image, sampled, route));
    assert_eq!(SetCounts::of(&steps).external.get(&set), Some(&2));
}

#[test]
fn runs_reading_their_destination_share_sets_per_page_and_reserve_a_layer_set_per_copy() {
    let steps = [geometry(drawn(
        [0, 0, 1, 0].map(|index| reading_its_destination(glyphs_on(index))),
    ))];
    let counts = SetCounts::of(&steps);
    assert_eq!(counts.textures[TextureSet::MaskAndDestination], 2);
    assert_eq!(counts.textures[TextureSet::Layer], 4);
}

#[test]
fn one_atlas_page_sampled_through_two_layouts_reserves_a_set_in_each() {
    let steps = [geometry(drawn([
        glyphs_on(0),
        reading_its_destination(glyphs_on(0)),
        glyphs_on(0),
    ]))];
    let counts = SetCounts::of(&steps);
    assert_eq!(counts.textures[TextureSet::Mask], 1);
    assert_eq!(counts.textures[TextureSet::MaskAndDestination], 1);
}

#[test]
fn every_run_over_a_layer_reserves_a_set_of_its_own_even_beside_identical_runs() {
    let program = GeometryRun::Program {
        sight: sight(fades([blended()]), Some(blended())),
        runs: vec![blended(), blended()],
    };
    let steps = [geometry([program])];
    let over_a_layer = 1 + 1 + 2;
    let copied_view_below = 1;
    assert_eq!(
        SetCounts::of(&steps).textures[TextureSet::Layer],
        over_a_layer + copied_view_below
    );
}

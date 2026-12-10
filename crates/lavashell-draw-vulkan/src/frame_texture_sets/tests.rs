// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameTextureSets, ReservedTextureSets, TextureLayout, TextureViews};
use crate::blank_texture::BlankTexture;
use crate::error::VulkanDrawError;
use crate::pipelines::{SetLayouts, WORKING_FORMAT};
use crate::resources::SetPool;
use crate::test_device::{DeviceTestFailure, open_test_device};
use ash::vk;
use lavashell_vulkan::{DescriptorSet, Device, Image, ImageDescription, ImageView, Sampler};
use std::collections::HashMap;
use std::sync::Arc;

const TEXTURES: TextureLayout = TextureLayout::Textures;

fn sampled_view(device: &Arc<Device>) -> Result<Arc<ImageView>, DeviceTestFailure> {
    let description = ImageDescription {
        format: WORKING_FORMAT.format(),
        extent: vk::Extent2D {
            width: 4,
            height: 4,
        },
        usage: vk::ImageUsageFlags::SAMPLED,
    };
    let image = Image::new(device, &description)?;
    Ok(ImageView::new(&image).map_err(lavashell_vulkan::Error::from)?)
}

fn reserving(device: &Arc<Device>, sets: usize) -> Result<FrameTextureSets, DeviceTestFailure> {
    let layouts = SetLayouts::new(device)?;
    let reserved = ReservedTextureSets {
        textures: SetPool::new(Arc::clone(&layouts.textures)).reserve(sets)?,
        single_image: SetPool::new(Arc::clone(&layouts.single_image)).reserve(sets)?,
        external: HashMap::new(),
    };
    let blank = BlankTexture::new(device)?;
    let linear_sampler = Sampler::linear_clamp(device).map_err(lavashell_vulkan::Error::from)?;
    Ok(FrameTextureSets::new(
        Arc::clone(blank.view()),
        linear_sampler,
        reserved,
    ))
}

const fn mask_of(view: &Arc<ImageView>) -> TextureViews<&Arc<ImageView>> {
    TextureViews {
        layer: None,
        mask: Some(view),
        image: None,
        destination: None,
    }
}

const fn layer_of(view: &Arc<ImageView>) -> TextureViews<&Arc<ImageView>> {
    TextureViews {
        layer: Some(view),
        mask: None,
        image: None,
        destination: None,
    }
}

fn assert_distinct(written: &[Arc<DescriptorSet>]) {
    for (index, set) in written.iter().enumerate() {
        assert!(
            !written[..index]
                .iter()
                .any(|earlier| Arc::ptr_eq(earlier, set))
        );
    }
}

#[test]
fn draws_over_the_same_views_share_one_set() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let page = sampled_view(&device)?;
    let mut sets = reserving(&device, 1)?;
    let first = sets.set(TEXTURES, &mask_of(&page))?;
    let again = sets.set(TEXTURES, &mask_of(&page))?;
    assert!(Arc::ptr_eq(&first, &again));
    Ok(())
}

#[test]
fn draws_over_other_views_or_the_same_view_in_another_slot_get_sets_of_their_own()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let [page, other_page] = [sampled_view(&device)?, sampled_view(&device)?];
    let mut sets = reserving(&device, 3)?;
    assert_distinct(&[
        sets.set(TEXTURES, &mask_of(&page))?,
        sets.set(TEXTURES, &mask_of(&other_page))?,
        sets.set(TEXTURES, &layer_of(&page))?,
    ]);
    Ok(())
}

#[test]
fn copies_of_one_source_share_a_single_image_set_apart_from_the_texture_sets()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let [source, other_source] = [sampled_view(&device)?, sampled_view(&device)?];
    let mut sets = reserving(&device, 2)?;
    let first = sets.single_image(&source)?;
    let again = sets.single_image(&source)?;
    assert!(Arc::ptr_eq(&first, &again));
    assert_distinct(&[
        first,
        sets.single_image(&other_source)?,
        sets.set(TEXTURES, &layer_of(&source))?,
    ]);
    Ok(())
}

#[test]
fn a_set_beyond_the_sets_reserved_for_its_layout_fails() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let [page, other_page] = [sampled_view(&device)?, sampled_view(&device)?];
    let mut sets = reserving(&device, 1)?;
    let _reserved: Arc<DescriptorSet> = sets.set(TEXTURES, &mask_of(&page))?;
    let _shared: Arc<DescriptorSet> = sets.set(TEXTURES, &mask_of(&page))?;
    let beyond = sets.set(TEXTURES, &mask_of(&other_page)).err();
    assert!(
        matches!(beyond, Some(VulkanDrawError::UnreservedDescriptorSet)),
        "{beyond:?}"
    );
    Ok(())
}

#[test]
fn a_frame_without_reserved_sets_of_a_layout_refuses_the_first_set() -> Result<(), DeviceTestFailure>
{
    let device = open_test_device()?;
    let page = sampled_view(&device)?;
    let mut sets = reserving(&device, 0)?;
    let refused = [
        sets.set(TEXTURES, &mask_of(&page)).err(),
        sets.single_image(&page).err(),
    ];
    for refusal in refused {
        assert!(
            matches!(refusal, Some(VulkanDrawError::UnreservedDescriptorSet)),
            "{refusal:?}"
        );
    }
    Ok(())
}

#[test]
fn a_view_made_after_an_earlier_view_was_dropped_never_shares_the_set_of_the_earlier_view()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let views = 8;
    let mut sets = reserving(&device, views)?;
    let mut written = Vec::new();
    for _view in 0..views {
        let page = sampled_view(&device)?;
        written.push(sets.set(TEXTURES, &mask_of(&page))?);
    }
    assert_distinct(&written);
    Ok(())
}

#[test]
fn frame_texture_sets_cross_threads() {
    fn require_send_and_sync<Shared: Send + Sync>() {}
    require_send_and_sync::<FrameTextureSets>();
}

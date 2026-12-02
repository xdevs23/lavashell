// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameTextureSets, ReservedSets, TextureLayout, TextureViews};
use crate::error::VulkanDrawError;
use crate::pipelines::{SetLayouts, WORKING_FORMAT};
use crate::test_device::{DeviceTestFailure, open_test_device};
use crate::texture_sets::{TextureSet, TextureSets};
use ash::vk;
use lavashell_vulkan::{DescriptorPool, DescriptorSet, Device, Image, ImageDescription, ImageView};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;

const MASK: TextureLayout = TextureLayout::Textures(TextureSet::Mask);
const LAYER: TextureLayout = TextureLayout::Textures(TextureSet::Layer);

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
    let room = NonZeroU32::try_from(u32::try_from(sets.max(1))?)?;
    let textures = TextureSets::try_build(|set| {
        let pool = DescriptorPool::new(&layouts.textures[set], room)
            .map_err(lavashell_vulkan::Error::from)?;
        Ok::<_, DeviceTestFailure>(ReservedSets::new(pool, sets))
    })?;
    Ok(FrameTextureSets::new(textures, HashMap::new()))
}

const fn mask_of(view: &Arc<ImageView>) -> TextureViews<&Arc<ImageView>> {
    TextureViews {
        layer: None,
        mask: Some(view),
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
fn draws_over_the_same_views_through_the_same_layout_share_one_set() -> Result<(), DeviceTestFailure>
{
    let device = open_test_device()?;
    let page = sampled_view(&device)?;
    let mut sets = reserving(&device, 1)?;
    let first = sets.set(MASK, &mask_of(&page))?;
    let again = sets.set(MASK, &mask_of(&page))?;
    assert!(Arc::ptr_eq(&first, &again));
    Ok(())
}

#[test]
fn draws_over_other_views_or_through_another_layout_get_sets_of_their_own()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let [page, other_page] = [sampled_view(&device)?, sampled_view(&device)?];
    let mut sets = reserving(&device, 2)?;
    assert_distinct(&[
        sets.set(MASK, &mask_of(&page))?,
        sets.set(MASK, &mask_of(&other_page))?,
        sets.set(LAYER, &TextureViews::of_layer(&page))?,
    ]);
    Ok(())
}

#[test]
fn a_set_beyond_the_sets_reserved_for_its_layout_fails() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let [page, other_page] = [sampled_view(&device)?, sampled_view(&device)?];
    let mut sets = reserving(&device, 1)?;
    let _reserved: Arc<DescriptorSet> = sets.set(MASK, &mask_of(&page))?;
    let _shared: Arc<DescriptorSet> = sets.set(MASK, &mask_of(&page))?;
    let beyond = sets.set(MASK, &mask_of(&other_page)).err();
    assert!(
        matches!(beyond, Some(VulkanDrawError::UnreservedTextureSet)),
        "{beyond:?}"
    );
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
        written.push(sets.set(MASK, &mask_of(&page))?);
    }
    assert_distinct(&written);
    Ok(())
}

#[test]
fn frame_texture_sets_cross_threads() {
    fn require_send_and_sync<Shared: Send + Sync>() {}
    require_send_and_sync::<FrameTextureSets>();
}

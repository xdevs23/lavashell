// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::glyph_atlas_host::DeviceAtlasHost;
use crate::sampled_state::SAMPLED;
use crate::staged_uploads::StagedCopy;
use ash::vk;
use lavashell_draw::{AtlasFormat, AtlasSlot, FramesInFlight, GlyphAtlas};
use lavashell_vulkan::{
    ColorFormat, CopyExtent, CopyRegion, Device, ImageDescription, ImageView, Recording,
    ResidentImage,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AtlasPage {
    pub(crate) format: AtlasFormat,
    pub(crate) index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MaskUpload {
    pub(crate) slot: AtlasSlot,
    pub(crate) offset: u64,
}

struct PageImage {
    side: u32,
    image: ResidentImage,
    view: Arc<ImageView>,
}

pub(crate) struct SurfaceGlyphs {
    host: DeviceAtlasHost,
    atlas: GlyphAtlas,
    pages: HashMap<AtlasPage, PageImage>,
}

impl AtlasPage {
    pub(crate) const fn of(slot: &AtlasSlot) -> Self {
        Self {
            format: slot.format,
            index: slot.page,
        }
    }
}

pub(crate) const fn color_format(format: AtlasFormat) -> ColorFormat {
    match format {
        AtlasFormat::R8 => ColorFormat::R8Unorm,
        AtlasFormat::Rgba8 => ColorFormat::R8G8B8A8Unorm,
    }
}

fn slot_region(slot: &AtlasSlot) -> Option<CopyRegion> {
    Some(CopyRegion {
        x: slot.left,
        y: slot.top,
        extent: CopyExtent {
            width: NonZeroU32::new(slot.width)?,
            height: NonZeroU32::new(slot.height)?,
        },
    })
}

fn created<T, E: Into<lavashell_vulkan::Error>>(
    result: Result<T, E>,
) -> Result<T, VulkanDrawError> {
    result.map_err(VulkanDrawError::at(BackendStep::CreateSurfaceImages))
}

impl PageImage {
    fn new(device: &Arc<Device>, format: AtlasFormat, side: u32) -> Result<Self, VulkanDrawError> {
        let description = ImageDescription {
            format: color_format(format).format(),
            extent: vk::Extent2D {
                width: side,
                height: side,
            },
            usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        };
        let image = created(ResidentImage::new(device, &description, SAMPLED.layout))?;
        Ok(Self {
            side,
            view: created(ImageView::new(image.image()))?,
            image,
        })
    }
}

impl SurfaceGlyphs {
    pub(crate) fn new(device: &Device) -> Result<Self, VulkanDrawError> {
        let host = DeviceAtlasHost::of(device)?;
        Ok(Self {
            atlas: GlyphAtlas::new(&host),
            host,
            pages: HashMap::new(),
        })
    }

    pub(crate) fn start_frame(
        &mut self,
        device: &Device,
        progress: FramesInFlight,
    ) -> Result<&mut GlyphAtlas, VulkanDrawError> {
        self.host.start_frame(device, progress)?;
        self.atlas.start_frame(&self.host);
        self.drop_pages_the_atlas_left();
        Ok(&mut self.atlas)
    }

    pub(crate) fn commit_frame(&mut self) {
        self.atlas.commit_frame();
        self.drop_pages_the_atlas_left();
    }

    fn drop_pages_the_atlas_left(&mut self) {
        let atlas = &self.atlas;
        self.pages
            .retain(|page, image| atlas.page_side(page.format, page.index) == Some(image.side));
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        uploads: &[MaskUpload],
    ) -> Result<Vec<StagedCopy>, VulkanDrawError> {
        let mut copies = Vec::new();
        for upload in uploads {
            let slot = &upload.slot;
            let page = match self.pages.entry(AtlasPage::of(slot)) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(missing) => {
                    missing.insert(PageImage::new(device, slot.format, slot.page_side)?)
                }
            };
            copies.extend(slot_region(slot).map(|region| StagedCopy {
                image: Arc::clone(page.image.image()),
                offset: upload.offset,
                region,
            }));
        }
        Ok(copies)
    }

    pub(crate) fn track_pages(
        &self,
        recording: &mut Recording,
        used: impl IntoIterator<Item = AtlasPage>,
    ) -> Result<(), VulkanDrawError> {
        for page in used {
            let image = (self.pages.get(&page)).ok_or(VulkanDrawError::AtlasPageNotHeld {
                format: page.format,
                page: page.index,
            })?;
            (recording.track_resident(&image.image))
                .map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
        }
        Ok(())
    }

    pub(crate) fn view(&self, page: AtlasPage) -> Result<&Arc<ImageView>, VulkanDrawError> {
        (self.pages.get(&page))
            .map(|image| &image.view)
            .ok_or(VulkanDrawError::AtlasPageNotHeld {
                format: page.format,
                page: page.index,
            })
    }
}

#[cfg(test)]
mod tests;

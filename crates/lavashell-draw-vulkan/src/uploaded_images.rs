// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::pipelines::WORKING_FORMAT;
use crate::sampled_state::SAMPLED;
use crate::staged_uploads::{StagedBytes, StagedCopy};
use ash::vk;
use lavashell_draw::{
    DrawError, FramesInFlight, ImageHandle, ImageId, ImageSampling, PixelExtent, WorkingImage,
};
use lavashell_vulkan::{
    CopyExtent, CopyRegion, Device, ImageDescription, ImageView, Recording, ResidentImage,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ImageLevels {
    Base,
    MipChain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ImageKey {
    pub(crate) id: ImageId,
    pub(crate) levels: ImageLevels,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImageUse {
    pub(crate) key: ImageKey,
    pub(crate) handle: ImageHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LevelPlace {
    pub(crate) left: u32,
    pub(crate) top: u32,
    pub(crate) extent: PixelExtent,
}

struct UploadedImage {
    image: ResidentImage,
    view: Arc<ImageView>,
    last_used: u64,
}

struct UnsubmittedUses {
    progress: FramesInFlight,
    keys: Vec<ImageKey>,
}

#[derive(Default)]
pub(crate) struct UploadedImages {
    images: HashMap<ImageKey, UploadedImage>,
    staged_images: Vec<ImageKey>,
    unsubmitted_uses: Option<UnsubmittedUses>,
}

impl ImageLevels {
    pub(crate) const fn of(sampling: ImageSampling) -> Self {
        match sampling {
            ImageSampling::Nearest | ImageSampling::Linear => Self::Base,
            ImageSampling::Mipmapped => Self::MipChain,
        }
    }

    pub(crate) fn places(self, base: PixelExtent) -> Result<Vec<LevelPlace>, DrawError> {
        let mut places = vec![LevelPlace {
            left: 0,
            top: 0,
            extent: base,
        }];
        let mut left = 0;
        while let (Self::MipChain, Some(halved)) =
            (self, places.last().and_then(|place| place.extent.halved()))
        {
            let extent = halved?;
            places.push(LevelPlace {
                left,
                top: base.height(),
                extent,
            });
            left += extent.width();
        }
        Ok(places)
    }
}

impl LevelPlace {
    fn copy_region(self) -> Option<CopyRegion> {
        Some(CopyRegion {
            x: self.left,
            y: self.top,
            extent: CopyExtent {
                width: NonZeroU32::new(self.extent.width())?,
                height: NonZeroU32::new(self.extent.height())?,
            },
        })
    }
}

fn f16_texels(level: &WorkingImage) -> Result<Vec<[u16; 4]>, DrawError> {
    (level.pixels().iter())
        .map(|pixel| pixel.to_f16_bits())
        .collect()
}

impl UploadedImage {
    fn stage(
        device: &Arc<Device>,
        image_use: &ImageUse,
        staged: &mut StagedBytes,
        copies: &mut Vec<StagedCopy>,
    ) -> Result<Self, DrawError> {
        let base = image_use.handle.pixels();
        let places = image_use.key.levels.places(base.extent())?;
        let reach = |edge: fn(&LevelPlace) -> u32| places.iter().map(edge).max().unwrap_or(0);
        let description = ImageDescription {
            format: WORKING_FORMAT.format(),
            extent: vk::Extent2D {
                width: reach(|place| place.left + place.extent.width()),
                height: reach(|place| place.top + place.extent.height()),
            },
            usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        };
        let image = ResidentImage::new(device, &description, SAMPLED.layout)
            .map_err(VulkanDrawError::at(BackendStep::CreateSurfaceImages))?;
        let mut level = Cow::Borrowed(base);
        for (number, place) in places.iter().enumerate() {
            if number > 0 {
                let Some(halved) = level.halved() else { break };
                level = Cow::Owned(halved?);
            }
            let texels = f16_texels(&level)?;
            let offset = staged.stage_texels(WORKING_FORMAT, bytemuck::cast_slice(&texels))?;
            copies.extend(place.copy_region().map(|region| StagedCopy {
                image: Arc::clone(image.image()),
                offset,
                region,
            }));
        }
        Ok(Self {
            view: ImageView::new(image.image())
                .map_err(VulkanDrawError::at(BackendStep::CreateSurfaceImages))?,
            image,
            last_used: 0,
        })
    }
}

impl UploadedImages {
    pub(crate) fn commit_frame(&mut self) {
        self.staged_images.clear();
        let Some(UnsubmittedUses { progress, keys }) = self.unsubmitted_uses.take() else {
            return;
        };
        for key in keys {
            if let Some(image) = self.images.get_mut(&key) {
                image.last_used = progress.drawing();
            }
        }
        (self.images).retain(|_, image| progress.may_still_read(image.last_used));
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        uses: &[ImageUse],
        staged: &mut StagedBytes,
        progress: FramesInFlight,
    ) -> Result<Vec<StagedCopy>, DrawError> {
        for never_uploaded in self.staged_images.drain(..) {
            let _dropped = self.images.remove(&never_uploaded);
        }
        let mut copies = Vec::new();
        for image_use in uses {
            if let Entry::Vacant(missing) = self.images.entry(image_use.key) {
                self.staged_images.push(image_use.key);
                let _staged = missing.insert(UploadedImage::stage(
                    device,
                    image_use,
                    staged,
                    &mut copies,
                )?);
            }
        }
        self.unsubmitted_uses = Some(UnsubmittedUses {
            progress,
            keys: uses.iter().map(|image_use| image_use.key).collect(),
        });
        Ok(copies)
    }

    pub(crate) fn track_used(
        &self,
        recording: &mut Recording,
        uses: &[ImageUse],
    ) -> Result<(), VulkanDrawError> {
        for image_use in uses {
            let uploaded =
                (self.images.get(&image_use.key)).ok_or(VulkanDrawError::ImageNotHeld {
                    image: image_use.key.id,
                })?;
            (recording.track_resident(&uploaded.image))
                .map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
        }
        Ok(())
    }

    pub(crate) fn view(&self, key: ImageKey) -> Result<&Arc<ImageView>, VulkanDrawError> {
        (self.images.get(&key))
            .map(|uploaded| &uploaded.view)
            .ok_or(VulkanDrawError::ImageNotHeld { image: key.id })
    }
}

#[cfg(test)]
mod tests;

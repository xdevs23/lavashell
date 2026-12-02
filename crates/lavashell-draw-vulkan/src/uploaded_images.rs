// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::held_images::HeldImages;
use crate::pipelines::WORKING_FORMAT;
use crate::sampled_state::SAMPLED;
use crate::staged_uploads::{StagedBytes, StagedCopy};
use crate::surface_state::created;
use ash::vk;
use lavashell_draw::{DrawError, ImageHandle, ImageId, ImageSampling, PixelExtent, WorkingImage};
use lavashell_vulkan::{
    CopyExtent, CopyRegion, Device, ImageDescription, ImageView, Recording, ResidentImage,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::{Arc, Weak};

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

pub(crate) struct UploadedImage {
    image: ResidentImage,
    view: Arc<ImageView>,
}

struct ImageUpload {
    key: ImageKey,
    image: Arc<UploadedImage>,
}

#[derive(Default)]
pub(crate) struct UploadedImages {
    shared: HashMap<ImageKey, Weak<UploadedImage>>,
}

#[derive(Default)]
pub(crate) struct FrameImages {
    images: HashMap<ImageKey, Arc<UploadedImage>>,
    uploads: Vec<ImageUpload>,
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
        let image = created(ResidentImage::new(device, &description, SAMPLED.layout))?;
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
            view: created(ImageView::new(image.image()))?,
            image,
        })
    }
}

impl UploadedImages {
    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        held: &HeldImages,
        uses: &[ImageUse],
        staged: &mut StagedBytes,
    ) -> Result<(FrameImages, Vec<StagedCopy>), DrawError> {
        self.shared.retain(|_, image| image.strong_count() > 0);
        let mut frame = FrameImages::default();
        let mut copies = Vec::new();
        for image_use in uses {
            let key = image_use.key;
            let Entry::Vacant(missing) = frame.images.entry(key) else {
                continue;
            };
            let known = (held.image(key)).or_else(|| self.shared.get(&key).and_then(Weak::upgrade));
            if let Some(known) = known {
                let _held_for_the_frame = missing.insert(known);
                continue;
            }
            let image = Arc::new(UploadedImage::stage(
                device,
                image_use,
                staged,
                &mut copies,
            )?);
            frame.uploads.push(ImageUpload {
                key,
                image: Arc::clone(&image),
            });
            let _held_for_the_frame = missing.insert(image);
        }
        Ok((frame, copies))
    }

    pub(crate) fn publish(&mut self, frame: &FrameImages) {
        for upload in &frame.uploads {
            let shared = Arc::downgrade(&upload.image);
            let _replaced_expired = self.shared.insert(upload.key, shared);
        }
    }
}

impl FrameImages {
    pub(crate) fn images(&self) -> impl Iterator<Item = (&ImageKey, &Arc<UploadedImage>)> {
        self.images.iter()
    }

    pub(crate) fn track(&self, recording: &mut Recording) -> Result<(), VulkanDrawError> {
        for uploaded in self.images.values() {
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

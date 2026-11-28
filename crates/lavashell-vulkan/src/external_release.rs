// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    Commands, Device, Error, ExportableImage, Image, ImageDescription, ImageState, QueueFamily,
    Recording, RenderTarget, Status, Submitted,
};
use ash::vk;
use std::sync::{Arc, Weak};

const RELEASED: ImageState = ImageState::new(vk::ImageLayout::GENERAL, QueueFamily::External);

pub struct PendingExternalRelease {
    submitted: Submitted,
    image: ExportableImage,
}

pub struct ExternalRelease {
    image: ExportableImage,
}

pub struct ImportedImage {
    image: Arc<Image>,
    exported_from: Weak<Image>,
}

pub struct HeldImage {
    release: ExternalRelease,
    image: Arc<Image>,
}

impl ExportableImage {
    pub fn release(self, mut recording: Recording) -> Result<PendingExternalRelease, Error> {
        recording.hand_over(self.image(), RELEASED)?;
        Ok(PendingExternalRelease {
            submitted: recording.finish()?.submit()?,
            image: self,
        })
    }
}

impl PendingExternalRelease {
    pub fn status(&self) -> Result<Status, Error> {
        self.submitted.status()
    }

    pub fn finish(self) -> Result<(ExternalRelease, Commands), Error> {
        let commands = self.submitted.reclaim()?;
        Ok((ExternalRelease { image: self.image }, commands))
    }
}

impl ExternalRelease {
    #[must_use]
    pub fn description(&self) -> ImageDescription {
        self.image.description()
    }

    #[must_use]
    pub fn exported_from(&self) -> Weak<Image> {
        Arc::downgrade(self.image.image())
    }
}

impl ImportedImage {
    pub fn new(device: &Arc<Device>, release: &ExternalRelease) -> Result<Self, Error> {
        let image = Image::import(device, &release.image.export()?)?;
        image.set_released(true);
        Ok(Self {
            image,
            exported_from: release.exported_from(),
        })
    }

    #[must_use]
    pub fn image(&self) -> &Arc<Image> {
        &self.image
    }
}

impl HeldImage {
    #[must_use]
    pub fn image(&self) -> &Arc<Image> {
        &self.image
    }

    pub fn release(self, mut recording: Recording) -> Result<PendingExternalRelease, Error> {
        recording.hand_over(&self.image, RELEASED)?;
        Ok(PendingExternalRelease {
            submitted: recording.finish()?.submit()?,
            image: self.release.image,
        })
    }

    pub fn submit_as_render_target(
        self,
        mut recording: Recording,
    ) -> Result<(Submitted, RenderTarget), Error> {
        recording.hand_over(&self.image, RELEASED)?;
        let recorded = recording.finish()?;
        recorded.submit_as_new_render_target(&self.image, RELEASED, Some(self.release))
    }
}

impl Recording {
    pub fn acquire(
        &mut self,
        image: &ImportedImage,
        release: ExternalRelease,
    ) -> Result<HeldImage, Error> {
        if !Weak::ptr_eq(&image.exported_from, &release.exported_from()) {
            return Err(Error::ForeignRelease);
        }
        self.take_over(&image.image, RELEASED)?;
        Ok(HeldImage {
            release,
            image: image.image.clone(),
        })
    }

    pub fn reacquire(&mut self, release: ExternalRelease) -> Result<ExportableImage, Error> {
        self.take_over(release.image.image(), RELEASED)?;
        Ok(release.image)
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::Image;
use std::sync::Arc;

pub struct RecordedImage<'image>(&'image Arc<Image>);

pub trait RecordableImage {
    fn recorded_image(&self) -> RecordedImage<'_>;
}

impl<'image> RecordedImage<'image> {
    pub(crate) const fn of(image: &'image Arc<Image>) -> Self {
        Self(image)
    }

    pub(crate) const fn image(&self) -> &'image Arc<Image> {
        self.0
    }
}

impl RecordableImage for Arc<Image> {
    fn recorded_image(&self) -> RecordedImage<'_> {
        RecordedImage::of(self)
    }
}

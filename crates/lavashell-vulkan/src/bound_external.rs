// SPDX-License-Identifier: GPL-3.0-only
use crate::{ExternalSampler, ImageView, ResidentImage};
use std::sync::Arc;

#[derive(Clone)]
pub struct BoundExternalImage {
    image: Arc<ResidentImage>,
    view: Arc<ImageView>,
    sampler: Arc<ExternalSampler>,
}

impl BoundExternalImage {
    #[must_use]
    pub const fn new(
        image: Arc<ResidentImage>,
        view: Arc<ImageView>,
        sampler: Arc<ExternalSampler>,
    ) -> Self {
        Self {
            image,
            view,
            sampler,
        }
    }

    #[must_use]
    pub const fn image(&self) -> &Arc<ResidentImage> {
        &self.image
    }

    #[must_use]
    pub const fn view(&self) -> &Arc<ImageView> {
        &self.view
    }

    #[must_use]
    pub const fn sampler(&self) -> &Arc<ExternalSampler> {
        &self.sampler
    }
}

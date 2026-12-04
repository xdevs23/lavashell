// SPDX-License-Identifier: GPL-3.0-only
use crate::Image;
use std::ops::Deref;
use std::sync::Arc;

pub(crate) struct RenderTargetClaim {
    image: Arc<Image>,
}

impl RenderTargetClaim {
    pub(crate) fn new(image: &Arc<Image>) -> Self {
        image.claim_for_render_target();
        Self {
            image: Arc::clone(image),
        }
    }
}

impl Deref for RenderTargetClaim {
    type Target = Arc<Image>;

    fn deref(&self) -> &Arc<Image> {
        &self.image
    }
}

impl Drop for RenderTargetClaim {
    fn drop(&mut self) {
        self.image.release_render_target_claim();
    }
}

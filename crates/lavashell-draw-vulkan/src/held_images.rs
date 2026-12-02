// SPDX-License-Identifier: GPL-3.0-only
use crate::uploaded_images::{FrameImages, ImageKey, UploadedImage};
use lavashell_draw::FramesInFlight;
use std::collections::HashMap;
use std::sync::Arc;

struct HeldImage {
    image: Arc<UploadedImage>,
    last_used: u64,
}

#[derive(Default)]
pub(crate) struct HeldImages {
    images: HashMap<ImageKey, HeldImage>,
}

impl HeldImages {
    pub(crate) fn image(&self, key: ImageKey) -> Option<Arc<UploadedImage>> {
        (self.images.get(&key)).map(|held| Arc::clone(&held.image))
    }

    pub(crate) fn commit_frame(&mut self, frame: &FrameImages, progress: FramesInFlight) {
        for (&key, image) in frame.images() {
            let held = HeldImage {
                image: Arc::clone(image),
                last_used: progress.drawing(),
            };
            let _held_before = self.images.insert(key, held);
        }
        (self.images).retain(|_, held| progress.may_still_read(held.last_used));
    }
}

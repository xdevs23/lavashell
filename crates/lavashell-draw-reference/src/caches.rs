// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    DrawError, FrameCache, GlyphMask, GlyphMaskKey, GlyphMasks, ImageHandle, ImageId, WorkingImage,
};
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Debug, Default)]
pub(crate) struct FrameCaches {
    glyph_masks: RefCell<FrameCache<GlyphMaskKey, Option<Arc<GlyphMask>>>>,
    halvings: RefCell<FrameCache<ImageId, Arc<[WorkingImage]>>>,
}

#[cfg(test)]
mod tests;

impl FrameCaches {
    pub(crate) fn start_frame(&mut self) {
        self.glyph_masks.get_mut().start_frame();
        self.halvings.get_mut().start_frame();
    }

    pub(crate) fn halvings(&self, image: &ImageHandle) -> Result<Arc<[WorkingImage]>, DrawError> {
        let mut cached = self.halvings.borrow_mut();
        let halvings =
            cached.get_or_try_insert_with(image.id(), |_| halvings_of(image.pixels()))?;
        Ok(Arc::clone(halvings))
    }

    pub(crate) fn glyph_mask(
        &self,
        key: GlyphMaskKey,
        masks: &dyn GlyphMasks,
    ) -> Result<Option<Arc<GlyphMask>>, DrawError> {
        let mut cached = self.glyph_masks.borrow_mut();
        let mask = cached.get_or_try_insert_with(key, |key| {
            (masks.rasterize(key))
                .map(|mask| mask.map(Arc::new))
                .map_err(|failure| DrawError::RasterizeGlyph { key: *key, failure })
        })?;
        Ok(mask.clone())
    }
}

fn halvings_of(full: &WorkingImage) -> Result<Arc<[WorkingImage]>, DrawError> {
    let mut halvings: Vec<WorkingImage> = Vec::new();
    while let Some(halved) = halvings.last().unwrap_or(full).halved() {
        halvings.push(halved?);
    }
    Ok(halvings.into())
}

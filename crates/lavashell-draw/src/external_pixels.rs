// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::image_brush::{ImageHandle, ImageSource};
use lavashell_ids::ExternalImageId;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct ExternalPixels {
    bound: HashMap<ExternalImageId, ImageHandle>,
}

impl ExternalPixels {
    pub fn bind(&mut self, image: ExternalImageId, pixels: ImageHandle) {
        let _earlier_pixels = self.bound.insert(image, pixels);
    }

    pub fn unbind(&mut self, image: &ExternalImageId) {
        let _unbound_pixels = self.bound.remove(image);
    }

    pub fn handle_of<'a>(&'a self, source: &'a ImageSource) -> Result<&'a ImageHandle, DrawError> {
        match source {
            ImageSource::Decoded { image: handle, .. } => Ok(handle),
            ImageSource::External { image, crop, .. } => {
                let handle = (self.bound.get(image))
                    .ok_or(DrawError::UnboundExternalImage(image.clone()))?;
                let extent = handle.pixels().extent();
                let within = |range: &Range<u32>, side: u32| !range.is_empty() && range.end <= side;
                if within(&crop.columns, extent.width()) && within(&crop.rows, extent.height()) {
                    Ok(handle)
                } else {
                    Err(DrawError::CropOutsideExternalImage {
                        image: image.clone(),
                        crop_columns: crop.columns.clone(),
                        crop_rows: crop.rows.clone(),
                        extent,
                    })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

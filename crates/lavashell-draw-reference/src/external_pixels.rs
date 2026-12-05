// SPDX-License-Identifier: GPL-3.0-only
use crate::REFERENCE_BACKEND_NAME;
use lavashell_draw::{DrawError, ImageHandle, ImageSource, PixelExtent};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_ids::ExternalImageId;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct ExternalPixels {
    bound: HashMap<ExternalImageId, ImageHandle>,
}

#[derive(Debug, thiserror::Error)]
#[error(
    "an image brush crops the external image {image:?} to columns {columns:?} and rows \
     {rows:?}, which do not lie within its bound pixels of {extent}"
)]
struct CropOutsideExternalImage {
    image: ExternalImageId,
    columns: Range<u32>,
    rows: Range<u32>,
    extent: PixelExtent,
}

impl NamesNextStep for CropOutsideExternalImage {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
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
                    Err(DrawError::BackendFailed {
                        backend: REFERENCE_BACKEND_NAME,
                        failure: ErasedFailure::of(CropOutsideExternalImage {
                            image: image.clone(),
                            columns: crop.columns.clone(),
                            rows: crop.rows.clone(),
                            extent,
                        }),
                    })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

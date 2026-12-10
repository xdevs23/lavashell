// SPDX-License-Identifier: GPL-3.0-only
use crate::REFERENCE_BACKEND_NAME;
use crate::sampled_image::SampledImage;
use lavashell_draw::{DrawError, ImageHandle, ImageSource, OutputHeadroom, PixelExtent};
use lavashell_error_chain::erased_failure::{ErasedCause, ErasedFailure};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_ids::ExternalImageId;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct ExternalPixels {
    bound: HashMap<ExternalImageId, Arc<SampledImage>>,
}

#[derive(Debug, thiserror::Error)]
#[error("the reference backend ran out of ids for the decoded pixels of an external image")]
struct DecodedImageIdsUsedUp;

impl NamesNextStep for DecodedImageIdsUsedUp {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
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

impl FromIterator<(ExternalImageId, Arc<SampledImage>)> for ExternalPixels {
    fn from_iter<Bindings>(bindings: Bindings) -> Self
    where
        Bindings: IntoIterator<Item = (ExternalImageId, Arc<SampledImage>)>,
    {
        Self {
            bound: bindings.into_iter().collect(),
        }
    }
}

impl ExternalPixels {
    pub fn handle_of(
        &self,
        source: &ImageSource,
        output_headroom: OutputHeadroom,
    ) -> Result<ImageHandle, DrawError> {
        match source {
            ImageSource::Decoded { image: handle, .. } => Ok(handle.clone()),
            ImageSource::External {
                image, crop, color, ..
            } => {
                let sampled = (self.bound.get(image))
                    .ok_or(DrawError::UnboundExternalImage(image.clone()))?;
                let extent = sampled.extent();
                let within = |range: &Range<u32>, side: u32| !range.is_empty() && range.end <= side;
                if !(within(&crop.columns, extent.width()) && within(&crop.rows, extent.height())) {
                    return Err(reference_failure(CropOutsideExternalImage {
                        image: image.clone(),
                        columns: crop.columns.clone(),
                        rows: crop.rows.clone(),
                        extent,
                    }));
                }
                ImageHandle::new(Arc::new(sampled.decoded(*color, output_headroom)?))
                    .ok_or_else(|| reference_failure(DecodedImageIdsUsedUp))
            }
        }
    }
}

fn reference_failure(failure: impl ErasedCause) -> DrawError {
    DrawError::BackendFailed {
        backend: REFERENCE_BACKEND_NAME,
        failure: ErasedFailure::of(failure),
    }
}

#[cfg(test)]
mod tests;

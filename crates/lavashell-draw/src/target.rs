// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::backend::{ReadbackPixels, ReadbackRequest};
use crate::color::{OutputColorSpace, OutputEncoding, PixelBuffer, WorkingPixel};
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;

#[derive(Clone, Debug, PartialEq)]
pub struct HostTarget {
    encoding: OutputEncoding,
    working: WorkingImage,
    output: PixelBuffer,
    staged: Vec<WorkingPixel>,
}

impl HostTarget {
    #[must_use]
    pub fn new(extent: PixelExtent, space: OutputColorSpace) -> Self {
        let encoding = OutputEncoding::new(space);
        Self {
            encoding,
            working: WorkingImage::transparent(extent),
            output: encoding.blank_buffer(extent),
            staged: Vec::new(),
        }
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.working.extent()
    }

    #[must_use]
    pub const fn working(&self) -> &WorkingImage {
        &self.working
    }

    #[must_use]
    pub const fn output(&self) -> &PixelBuffer {
        &self.output
    }

    pub fn store_region(
        &mut self,
        image: &WorkingImage,
        region: &PixelRange,
    ) -> Result<(), DrawError> {
        self.staged.clear();
        for (x, y) in region.pixels() {
            self.staged.push(image.pixel(x, y).quantize_f16()?);
        }
        for ((x, y), pixel) in region.pixels().zip(&self.staged) {
            *self.working.pixel_mut(x, y) = *pixel;
        }
        self.encoding
            .encode_region(&self.working, region, &mut self.output)
    }

    #[must_use]
    pub fn readback(&self, request: ReadbackRequest) -> ReadbackPixels {
        match request {
            ReadbackRequest::None => ReadbackPixels::None,
            ReadbackRequest::WorkingPixels => ReadbackPixels::Working(self.working.clone()),
            ReadbackRequest::OutputPixels => ReadbackPixels::Output(self.output.clone()),
            ReadbackRequest::WorkingAndOutputPixels => ReadbackPixels::WorkingAndOutput {
                working: self.working.clone(),
                output: self.output.clone(),
            },
        }
    }
}

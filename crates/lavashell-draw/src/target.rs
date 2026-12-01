// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::backend::{ReadbackPixels, ReadbackRequest};
use crate::color::{LastPixel, OutputColorSpace, OutputEncoding, PixelBuffer, WorkingPixel};
use crate::external_pixels::ExternalPixels;
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;
use lavashell_ids::SurfaceKey;

#[derive(Debug)]
pub struct HostTarget {
    key: SurfaceKey,
    encoding: OutputEncoding,
    working: WorkingImage,
    output: PixelBuffer,
    staged: Vec<WorkingPixel>,
    external: ExternalPixels,
}

impl HostTarget {
    #[must_use]
    pub fn new(extent: PixelExtent, space: OutputColorSpace) -> Self {
        let encoding = OutputEncoding::new(space);
        Self {
            key: SurfaceKey::unique(),
            encoding,
            working: WorkingImage::transparent(extent),
            output: encoding.blank_buffer(extent),
            staged: Vec::new(),
            external: ExternalPixels::default(),
        }
    }

    #[must_use]
    pub const fn external(&self) -> &ExternalPixels {
        &self.external
    }

    pub const fn external_mut(&mut self) -> &mut ExternalPixels {
        &mut self.external
    }

    #[must_use]
    pub const fn key(&self) -> &SurfaceKey {
        &self.key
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
        let mut last = LastPixel::new();
        for (x, y) in region.pixels() {
            self.staged
                .push(last.try_derived(image.pixel(x, y), WorkingPixel::quantize_f16)?);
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

// SPDX-License-Identifier: GPL-3.0-only
use crate::external_pixels::ExternalPixels;
use crate::half_float::HalfFloatRounding;
use crate::host_output_encoder::HostOutputEncoder;
use crate::last_pixel::LastPixel;
use crate::pixel_buffer::PixelBuffer;
use lavashell_draw::{
    DrawError, OutputColorSpace, OutputHeadroom, PixelExtent, PixelRange, WorkingImage,
    WorkingPixel,
};
use lavashell_ids::SurfaceKey;

#[derive(Debug)]
pub struct HostTarget {
    key: SurfaceKey,
    encoder: HostOutputEncoder,
    working: WorkingImage,
    output: PixelBuffer,
    staged: Vec<WorkingPixel>,
    external: ExternalPixels,
}

impl HostTarget {
    #[must_use]
    pub fn new(extent: PixelExtent, space: OutputColorSpace) -> Self {
        let encoder = HostOutputEncoder::new(space);
        Self {
            key: SurfaceKey::unique(),
            encoder,
            working: WorkingImage::transparent(extent),
            output: encoder.blank_buffer(extent),
            staged: Vec::new(),
            external: ExternalPixels::default(),
        }
    }

    #[must_use]
    pub const fn output_headroom(&self) -> OutputHeadroom {
        self.encoder.space().headroom()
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

    pub(crate) const fn encoder(&self) -> HostOutputEncoder {
        self.encoder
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
                .push(last.try_derived(image.pixel(x, y), |pixel| {
                    HalfFloatRounding::NearestEven.quantize_pixel(pixel)
                })?);
        }
        for ((x, y), pixel) in region.pixels().zip(&self.staged) {
            *self.working.pixel_mut(x, y) = *pixel;
        }
        self.encoder
            .encode_region(&self.working, region, &mut self.output)
    }
}

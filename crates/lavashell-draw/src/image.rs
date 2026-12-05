// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::{self, WorkingPixel};
use crate::geometry::{PixelExtent, PixelRange};

#[derive(Clone, Debug, PartialEq)]
pub struct WorkingImage {
    extent: PixelExtent,
    pixels: Vec<WorkingPixel>,
}

impl WorkingImage {
    #[must_use]
    pub fn transparent(extent: PixelExtent) -> Self {
        Self {
            extent,
            pixels: vec![WorkingPixel::TRANSPARENT; extent.pixel_count()],
        }
    }

    pub fn from_pixels(extent: PixelExtent, pixels: Vec<WorkingPixel>) -> Result<Self, DrawError> {
        let (expected, actual) = (extent.pixel_count(), pixels.len());
        if expected == actual {
            Ok(Self { extent, pixels })
        } else {
            Err(DrawError::PixelBufferLength { expected, actual })
        }
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub fn pixels(&self) -> &[WorkingPixel] {
        &self.pixels
    }

    fn index(&self, x: u32, y: u32) -> usize {
        self.extent.pixel_index(x, y)
    }

    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> WorkingPixel {
        self.pixels[self.index(x, y)]
    }

    pub fn pixel_mut(&mut self, x: u32, y: u32) -> &mut WorkingPixel {
        let index = self.index(x, y);
        &mut self.pixels[index]
    }

    #[must_use]
    pub fn row(&self, y: u32) -> &[WorkingPixel] {
        &self.pixels[self.extent.row_offsets(y)]
    }

    pub fn row_mut(&mut self, y: u32) -> &mut [WorkingPixel] {
        let row = self.extent.row_offsets(y);
        &mut self.pixels[row]
    }

    pub fn reset(&mut self, extent: PixelExtent) {
        self.extent = extent;
        self.pixels.clear();
        self.pixels
            .resize(extent.pixel_count(), WorkingPixel::TRANSPARENT);
    }

    pub fn fill(&mut self, region: &PixelRange, pixel: WorkingPixel) {
        for y in region.rows.clone() {
            let row = self.row_mut(y);
            row[region.column_offsets()].fill(pixel);
        }
    }

    pub fn write_f16_texels(&self, texels: &mut [[u16; 4]]) -> Result<(), DrawError> {
        color::write_f16_texels(&self.pixels, texels)
    }
}

#[cfg(test)]
mod tests;

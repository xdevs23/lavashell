// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blur::BlurEdgeMode;
use crate::color::{self, WorkingPixel};
use crate::geometry::{PixelExtent, PixelRange};
use crate::scalar::{ScalarError, whole_number_at_or_below};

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

    pub(crate) fn sample(&self, x: i64, y: i64, edge_mode: BlurEdgeMode) -> WorkingPixel {
        let inside = |value: i64, size: u32| {
            let size = i64::from(size);
            let inside = match edge_mode {
                BlurEdgeMode::Decal => (0..size).contains(&value).then_some(value),
                BlurEdgeMode::Clamp => Some(value.clamp(0, size - 1)),
            };
            inside.and_then(|value| u32::try_from(value).ok())
        };
        match (
            inside(x, self.extent.width()),
            inside(y, self.extent.height()),
        ) {
            (Some(x), Some(y)) => self.pixel(x, y),
            (None, _) | (_, None) => WorkingPixel::TRANSPARENT,
        }
    }

    pub(crate) fn sample_linear(&self, x: f64, y: f64) -> Result<WorkingPixel, ScalarError> {
        let (columns, rows) = (
            linear_taps(x, self.extent.width())?,
            linear_taps(y, self.extent.height())?,
        );
        let row = |y: u32| {
            let [(left, left_weight), (right, right_weight)] = columns;
            self.pixel(left, y) * left_weight + self.pixel(right, y) * right_weight
        };
        let [(top, top_weight), (bottom, bottom_weight)] = rows;
        Ok(row(top) * top_weight + row(bottom) * bottom_weight)
    }

    pub(crate) fn copy_of(&self, region: &PixelRange, extent: PixelExtent) -> Self {
        let mut copy = Self::transparent(extent);
        let columns = region.column_offsets();
        for (copy_row, y) in (0..).zip(region.rows.clone()) {
            copy.row_mut(copy_row)
                .copy_from_slice(&self.row(y)[columns.clone()]);
        }
        copy
    }
}

fn linear_taps(position: f64, size: u32) -> Result<[(u32, f64); 2], ScalarError> {
    let last = size - 1;
    let centred = (position - 0.5).clamp(0.0, f64::from(last));
    let low = whole_number_at_or_below(centred, last).ok_or(ScalarError::NotFinite(position))?;
    let high = low.saturating_add(1).min(last);
    let fraction = centred - f64::from(low);
    Ok([(low, 1.0 - fraction), (high, fraction)])
}

#[cfg(test)]
mod tests;

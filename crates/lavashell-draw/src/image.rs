// SPDX-License-Identifier: GPL-3.0-only
use crate::blur::BlurEdgeMode;
use crate::color::WorkingPixel;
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

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub fn pixels(&self) -> &[WorkingPixel] {
        &self.pixels
    }

    fn index(&self, x: u32, y: u32) -> usize {
        (y as usize) * (self.extent.width() as usize) + (x as usize)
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
        let start = self.index(0, y);
        &self.pixels[start..start + self.extent.width() as usize]
    }

    pub fn row_mut(&mut self, y: u32) -> &mut [WorkingPixel] {
        let start = self.index(0, y);
        let width = self.extent.width() as usize;
        &mut self.pixels[start..start + width]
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
            row[region.columns.start as usize..region.columns.end as usize].fill(pixel);
        }
    }

    pub(crate) fn sample(&self, x: isize, y: isize, edge_mode: BlurEdgeMode) -> WorkingPixel {
        let (width, height) = (
            (self.extent.width() as usize).cast_signed(),
            (self.extent.height() as usize).cast_signed(),
        );
        let inside = |value: isize, size: isize| match edge_mode {
            BlurEdgeMode::Decal => (0..size).contains(&value).then_some(value),
            BlurEdgeMode::Clamp => Some(value.clamp(0, size - 1)),
        };
        match (inside(x, width), inside(y, height)) {
            (Some(x), Some(y)) => {
                self.pixels[y.cast_unsigned() * width.cast_unsigned() + x.cast_unsigned()]
            }
            (None, _) | (_, None) => WorkingPixel::TRANSPARENT,
        }
    }

    pub(crate) fn copy_of(&self, region: &PixelRange, extent: PixelExtent) -> Self {
        let mut copy = Self::transparent(extent);
        let columns = region.columns.start as usize..region.columns.end as usize;
        for (copy_row, y) in (0..).zip(region.rows.clone()) {
            copy.row_mut(copy_row)
                .copy_from_slice(&self.row(y)[columns.clone()]);
        }
        copy
    }
}

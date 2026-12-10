// SPDX-License-Identifier: GPL-3.0-only
use super::Painter;
use crate::caches::FrameCaches;
use lavashell_draw::{
    AffineTransform, DrawError, ImageBrush, ImageHandle, ImageSampling, PixelRange, PixelRect,
    PrimitiveOp, ScalarError, ShapeArena, WorkingImage, WorkingPixel, mip_level_of_detail,
    whole_number_at_or_below,
};
use std::ops::Range;
use std::sync::Arc;

impl Painter<'_> {
    pub(super) fn draw_image(
        self,
        image: &mut WorkingImage,
        op: &PrimitiveOp,
        shapes: &ShapeArena,
        area: PixelRect,
        brush: &ImageBrush,
    ) -> Result<(), DrawError> {
        let handle = self
            .external
            .handle_of(&brush.image, self.output_headroom)?;
        let sampler = ImageSampler::new(self.caches, &handle, brush, op.paint_from_device()?)?;
        self.draw_shape(image, op, shapes, area, |x, y| sampler.sample(x, y))
    }
}

struct ImageSampler<'i> {
    full: &'i WorkingImage,
    halvings: Arc<[WorkingImage]>,
    readable: PixelRange,
    image_from_device: AffineTransform,
    level_of_detail: f64,
    sampling: ImageSampling,
}

impl<'i> ImageSampler<'i> {
    fn new(
        caches: &FrameCaches,
        handle: &'i ImageHandle,
        brush: &ImageBrush,
        paint_from_device: AffineTransform,
    ) -> Result<Self, DrawError> {
        let image_from_device = brush.image_from(paint_from_device)?;
        let level_of_detail = mip_level_of_detail(image_from_device);
        let sampling = brush.image.sampling();
        let halvings = match sampling {
            ImageSampling::Mipmapped if level_of_detail > 0.0 => caches.halvings(handle)?,
            ImageSampling::Nearest | ImageSampling::Linear | ImageSampling::Mipmapped => {
                Arc::default()
            }
        };
        Ok(Self {
            full: handle.pixels(),
            readable: brush.image.readable(handle.pixels().extent()),
            halvings,
            image_from_device,
            level_of_detail,
            sampling,
        })
    }

    fn sample(&self, x: f64, y: f64) -> Result<WorkingPixel, DrawError> {
        let (u, v) = self.image_from_device.apply(x, y);
        Ok(match self.sampling {
            ImageSampling::Nearest => {
                let readable = &self.readable;
                self.level(0).pixel(
                    texel_at_or_below(u, &readable.columns)?,
                    texel_at_or_below(v, &readable.rows)?,
                )
            }
            ImageSampling::Linear => self.bilinear(0, u, v)?,
            ImageSampling::Mipmapped => {
                let (finer, number) = ((0..=self.halvings.len()).zip(0..))
                    .take_while(|&(_, number)| f64::from(number) <= self.level_of_detail)
                    .last()
                    .unwrap_or((0, 0));
                let coarser = (finer + 1).min(self.halvings.len());
                let between = (self.level_of_detail - f64::from(number)).clamp(0.0, 1.0);
                (self.bilinear(finer, u, v)?).lerp(self.bilinear(coarser, u, v)?, between)
            }
        })
    }

    fn level(&self, level: usize) -> &WorkingImage {
        match level.checked_sub(1) {
            Some(halving) => &self.halvings[halving],
            None => self.full,
        }
    }

    fn bilinear(&self, level: usize, u: f64, v: f64) -> Result<WorkingPixel, DrawError> {
        let full = self.level(0).extent();
        let image = self.level(level);
        let extent = image.extent();
        let readable = match level {
            0 => self.readable.clone(),
            _ => extent.pixel_range(),
        };
        let x = u * f64::from(extent.width()) / f64::from(full.width()) - 0.5;
        let y = v * f64::from(extent.height()) / f64::from(full.height()) - 0.5;
        let (left, right, across) = neighbours(x, &readable.columns)?;
        let (top, bottom, down) = neighbours(y, &readable.rows)?;
        let upper = image.pixel(left, top).lerp(image.pixel(right, top), across);
        let lower = image
            .pixel(left, bottom)
            .lerp(image.pixel(right, bottom), across);
        Ok(upper.lerp(lower, down))
    }
}

fn texel_at_or_below(position: f64, readable: &Range<u32>) -> Result<u32, DrawError> {
    let (first, last) = (
        readable.start,
        readable.end.saturating_sub(1).max(readable.start),
    );
    let clamped = position.clamp(f64::from(first), f64::from(last));
    whole_number_at_or_below(clamped, last).ok_or(ScalarError::NotFinite(position).into())
}

fn neighbours(position: f64, readable: &Range<u32>) -> Result<(u32, u32, f64), DrawError> {
    let below = position.floor();
    let first = texel_at_or_below(below, readable)?;
    let second = texel_at_or_below(below + 1.0, readable)?;
    Ok((first, second, position - below))
}

#[cfg(test)]
mod tests;

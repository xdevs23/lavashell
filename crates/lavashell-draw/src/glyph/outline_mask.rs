// SPDX-License-Identifier: GPL-3.0-only
use super::{COVERAGE_LEVELS, GlyphMask, GlyphMaskKind, GlyphMaskPixels};
use crate::DrawError;
use crate::coverage::{CoverageRow, PixelCoverage, inside_spans};
use crate::geometry::{AffineTransform, PixelExtent, pixel_at_or_above, pixel_at_or_below};
use crate::path::{FillRule, FlatSegment, PathData, flatten_path};
use crate::scalar::whole_number_at_or_below;
use crate::shape::PathShape;
use std::sync::Arc;

impl GlyphMask {
    pub fn of_outline(
        outline: &PathData,
        rule: FillRule,
        kind: GlyphMaskKind,
    ) -> Result<Option<Self>, DrawError> {
        let columns = kind.columns_per_pixel();
        let widening = f64::from(columns);
        let widened = flatten_path(outline, AffineTransform::scale(widening, 1.0)?)?;
        let Some(widened) = PathShape::of_segments(widened.into(), rule)? else {
            return Ok(None);
        };
        let bounds = widened.bounds();
        let left = pixel_at_or_below(bounds.min_x() / widening)?;
        let top = pixel_at_or_below(bounds.min_y())?;
        let width = pixel_count(left, pixel_at_or_above(bounds.max_x() / widening)?)?;
        let height = pixel_count(top, pixel_at_or_above(bounds.max_y())?)?;
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let extent = PixelExtent::new(width, height)?;
        let shift = [f64::from(left) * widening, f64::from(top)];
        let local: Arc<[FlatSegment]> = (widened.segments().iter())
            .map(|segment| {
                let [start, end] =
                    [segment.start(), segment.end()].map(|[x, y]| [x - shift[0], y - shift[1]]);
                FlatSegment::new(start, end)
            })
            .collect::<Result<_, _>>()?;
        let Some(local) = PathShape::of_segments(local, rule)? else {
            return Ok(None);
        };
        let coverage = PixelCoverage::of_path(&local);
        let pixels = match kind {
            GlyphMaskKind::Aliased => GlyphMaskPixels::R8(centres_inside(extent, &local, rule)),
            GlyphMaskKind::Grayscale => {
                GlyphMaskPixels::R8(sample(extent, &coverage, |row, x| byte_of(row.at(x)))?)
            }
            GlyphMaskKind::SubpixelRgb => {
                GlyphMaskPixels::Rgba8(subpixels(extent, &coverage, columns, |thirds| thirds)?)
            }
            GlyphMaskKind::SubpixelBgr => GlyphMaskPixels::Rgba8(subpixels(
                extent,
                &coverage,
                columns,
                |[left, middle, right]| [right, middle, left],
            )?),
        };
        Self::new(left, top, extent, pixels).map(Some)
    }
}

fn sample<P>(
    extent: PixelExtent,
    coverage: &PixelCoverage,
    pixel: impl Fn(&CoverageRow<'_>, u32) -> Result<P, DrawError>,
) -> Result<Vec<P>, DrawError> {
    let pixel = &pixel;
    (0..extent.height())
        .flat_map(|y| {
            let row = coverage.row(y);
            (0..extent.width()).map(move |x| pixel(&row, x))
        })
        .collect()
}

fn centres_inside(extent: PixelExtent, outline: &PathShape, rule: FillRule) -> Vec<u8> {
    (0..extent.height())
        .flat_map(|y| {
            let spans = inside_spans(outline.segments(), rule, f64::from(y) + 0.5);
            (0..extent.width()).map(move |x| {
                let centre = f64::from(x) + 0.5;
                let inside = (spans.iter()).any(|&(left, right)| left < centre && centre <= right);
                if inside { u8::MAX } else { 0 }
            })
        })
        .collect()
}

fn subpixels(
    extent: PixelExtent,
    coverage: &PixelCoverage,
    columns: u32,
    order: impl Fn([f64; 3]) -> [f64; 3],
) -> Result<Vec<[u8; 4]>, DrawError> {
    sample(extent, coverage, |row, x| {
        let thirds = [0, 1, 2].map(|third| row.at(columns * x + third));
        let [red, green, blue] = order(thirds).map(byte_of);
        let whole = byte_of(thirds.iter().sum::<f64>() / f64::from(columns));
        Ok([red?, green?, blue?, whole?])
    })
}

fn byte_of(coverage: f64) -> Result<u8, DrawError> {
    whole_number_at_or_below(coverage * COVERAGE_LEVELS + 0.5, u32::from(u8::MAX))
        .and_then(|byte| u8::try_from(byte).ok())
        .ok_or(DrawError::OutsideUnitInterval(coverage))
}

fn pixel_count(start: i32, end: i32) -> Result<u32, DrawError> {
    u32::try_from(end - start).map_err(|_end_before_start| DrawError::GeometryOverflow)
}

#[cfg(test)]
mod tests;

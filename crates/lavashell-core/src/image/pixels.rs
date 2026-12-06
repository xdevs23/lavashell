// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::PixelSize;
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};

type Rgba8 = [u8; 4];

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    pub enum PixelFormat {
        StraightSrgbRgba8,
        PremultipliedSrgbRgba8,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PixelImageError {
    #[error("an image of {} by {} pixels has no pixels", size.width, size.height)]
    NoPixels { size: PixelSize },
    #[error(
        "the bytes of an image of {} by {} pixels outnumber the addressable memory",
        size.width,
        size.height
    )]
    ByteCountOverflow { size: PixelSize },
    #[error(
        "an image of {} by {} pixels takes {expected} bytes in its pixel format, and {actual} \
         bytes were given",
        size.width,
        size.height
    )]
    ByteCount {
        size: PixelSize,
        expected: usize,
        actual: usize,
    },
    #[error("the pixel at {x}, {y} of a premultiplied image has a color channel above its alpha")]
    ColorAboveAlpha { x: u32, y: u32 },
}

impl NamesNextStep for PixelImageError {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

pub(super) fn check_pixels(
    bytes: &[u8],
    size: PixelSize,
    format: PixelFormat,
) -> Result<(), PixelImageError> {
    if size.width == 0 || size.height == 0 {
        return Err(PixelImageError::NoPixels { size });
    }
    let overflow = PixelImageError::ByteCountOverflow { size };
    let pixel_count = usize::try_from(u64::from(size.width) * u64::from(size.height))
        .map_err(|_beyond_usize| overflow)?;
    let expected = (pixel_count.checked_mul(size_of::<Rgba8>())).ok_or(overflow)?;
    if bytes.len() != expected {
        return Err(PixelImageError::ByteCount {
            size,
            expected,
            actual: bytes.len(),
        });
    }
    match format {
        PixelFormat::StraightSrgbRgba8 => Ok(()),
        PixelFormat::PremultipliedSrgbRgba8 => {
            let row_length = usize::try_from(size.width).map_err(|_beyond_usize| overflow)?;
            let (pixels, _length_checked_above): (&[Rgba8], _) = bytes.as_chunks();
            check_premultiplied(pixels, size, row_length)
        }
    }
}

fn check_premultiplied(
    pixels: &[Rgba8],
    size: PixelSize,
    row_length: usize,
) -> Result<(), PixelImageError> {
    (0..size.height)
        .zip(pixels.chunks_exact(row_length))
        .flat_map(|(y, row)| {
            (0..size.width)
                .zip(row)
                .map(move |(x, &pixel)| (x, y, pixel))
        })
        .find(|&(_, _, pixel)| color_above_alpha(pixel))
        .map_or(Ok(()), |(x, y, _)| {
            Err(PixelImageError::ColorAboveAlpha { x, y })
        })
}

fn color_above_alpha([red, green, blue, alpha]: Rgba8) -> bool {
    [red, green, blue]
        .into_iter()
        .any(|channel| channel > alpha)
}

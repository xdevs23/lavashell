// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{AffineTransform, LARGEST_FRAMEBUFFER_PX, PixelRect, pixel_at_or_below};
use crate::shape::ClipStack;

const FRAMEBUFFER_BITS: u32 = LARGEST_FRAMEBUFFER_PX.bit_width();
const LEAF_SUBPIXEL_HALF_BITS: u32 = (f64::MANTISSA_DIGITS - 1 - FRAMEBUFFER_BITS - 1) / 2;

fn split_leaf_coordinate(value: f64) -> Result<(i32, f64), DrawError> {
    let base = pixel_at_or_below(value)?;
    let half = f64::from(1_u32 << LEAF_SUBPIXEL_HALF_BITS);
    let scale = half * half;
    let frac = ((value - f64::from(base)) * scale).round() / scale;
    if frac >= 1.0 {
        let next = base.checked_add(1).ok_or(DrawError::GeometryOverflow)?;
        Ok((next, 0.0))
    } else {
        Ok((base, frac))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    offset: [i32; 2],
    clip: Option<ClipStack>,
}

impl Placement {
    pub const ROOT: Self = Self {
        offset: [0, 0],
        clip: None,
    };

    pub(crate) fn of_leaf(
        transform: AffineTransform,
        clip: Option<ClipStack>,
    ) -> Result<(Self, AffineTransform), DrawError> {
        let [m0, m1, m2, m3, x, y] = transform.matrix();
        let (left, local_x) = split_leaf_coordinate(x)?;
        let (top, local_y) = split_leaf_coordinate(y)?;
        let local = AffineTransform::new([m0, m1, m2, m3, local_x, local_y])?;
        Ok((
            Self {
                offset: [left, top],
                clip,
            },
            local,
        ))
    }

    #[must_use]
    pub const fn offset(self) -> [i32; 2] {
        self.offset
    }

    #[must_use]
    pub const fn clip(self) -> Option<ClipStack> {
        self.clip
    }

    pub(crate) const fn without_clip(self) -> Self {
        Self { clip: None, ..self }
    }

    #[must_use]
    pub fn device_rect(self, local: PixelRect) -> PixelRect {
        local.translated(self.offset.map(f64::from))
    }

    #[must_use]
    pub fn local_rect(self, device: PixelRect) -> PixelRect {
        device.translated(self.offset.map(|offset| -f64::from(offset)))
    }

    pub fn device_pixel(self, [x, y]: [i32; 2]) -> Result<[i32; 2], DrawError> {
        let [left, top] = self.offset;
        (x.checked_add(left))
            .zip(y.checked_add(top))
            .map(|(x, y)| [x, y])
            .ok_or(DrawError::GeometryOverflow)
    }

    pub fn device_from_local(self) -> Result<AffineTransform, DrawError> {
        let [x, y] = self.offset.map(f64::from);
        AffineTransform::translation(x, y)
    }

    #[must_use]
    pub fn visible(self, local: PixelRect) -> Option<PixelRect> {
        let placed = self.device_rect(local);
        match self.clip.and_then(|clip| clip.bounds()) {
            Some(bounds) => placed.intersect(bounds),
            None => Some(placed),
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{AffineTransform, PixelRect, pixel_at_or_below};
use crate::shape::ClipStack;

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
        let [.., x, y] = transform.matrix();
        let offset = [pixel_at_or_below(x)?, pixel_at_or_below(y)?];
        let [left, top] = offset.map(f64::from);
        let local = AffineTransform::translation(-left, -top)?.concat(transform)?;
        Ok((Self { offset, clip }, local))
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

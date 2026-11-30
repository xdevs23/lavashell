// SPDX-License-Identifier: GPL-3.0-only
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    CornerRadii, CornerRadius, DrawError, PixelRect, RoundedBox, RoundedRect, narrow_f64_to_f32,
};

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EncodedBox {
    origin: [f32; 2],
    size: [f32; 2],
    radii: [f32; 4],
}

pub(crate) fn narrowed<const N: usize>(values: [f64; N]) -> Result<[f32; N], DrawError> {
    let mut narrowed = [0.0; N];
    for (slot, value) in narrowed.iter_mut().zip(values) {
        *slot = narrow_f64_to_f32(value)?;
    }
    Ok(narrowed)
}

impl EncodedBox {
    pub(crate) fn of(shape: RoundedBox) -> Result<Self, DrawError> {
        Ok(Self {
            origin: narrowed(shape.origin())?,
            size: narrowed(shape.size())?,
            radii: narrowed(shape.radii())?,
        })
    }

    pub(crate) fn decoded(self) -> Result<RoundedBox, DrawError> {
        let ([x, y], [width, height]) = (self.origin.map(f64::from), self.size.map(f64::from));
        let [top_left, top_right, bottom_right, bottom_left] = self
            .radii
            .map(|radius| CornerRadius::circular(f64::from(radius)));
        RoundedBox::of(&RoundedRect::new(
            PixelRect::from_origin_size(x, y, width, height)?,
            CornerRadii::new(top_left?, top_right?, bottom_right?, bottom_left?),
        ))
    }
}

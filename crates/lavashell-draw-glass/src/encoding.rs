// SPDX-License-Identifier: GPL-3.0-only
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{DrawError, RoundedBox, narrow_f64_to_f32};

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EncodedBox {
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub radii: [f32; 4],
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
}

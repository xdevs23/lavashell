// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::narrowed;
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{DestinationBlur, DrawError, NonNegativeScalar, ReadsDestination};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Optics {
    pub refraction: NonNegativeScalar,
    pub dispersion: NonNegativeScalar,
    pub rim: NonNegativeScalar,
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EncodedOptics {
    pub refraction: f32,
    pub dispersion: f32,
    pub rim: f32,
}

impl Optics {
    pub(crate) fn reads(
        self,
        blur: Option<DestinationBlur>,
    ) -> Result<ReadsDestination, DrawError> {
        let furthest_shift = self.refraction.get() + self.dispersion.get();
        Ok(ReadsDestination {
            reach: NonNegativeScalar::new(furthest_shift)?,
            blur,
        })
    }

    pub(crate) fn encoded(self) -> Result<EncodedOptics, DrawError> {
        let [refraction, dispersion, rim] =
            narrowed([self.refraction, self.dispersion, self.rim].map(NonNegativeScalar::get))?;
        Ok(EncodedOptics {
            refraction,
            dispersion,
            rim,
        })
    }
}

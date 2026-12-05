// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::{EncodedBox, narrowed};
use crate::optics::{EncodedOptics, Optics};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    DestinationBlur, DrawError, NonNegativeScalar, PixelRect, Program, ProgramCall,
    ReadsDestination, RoundedBox, narrow_f64_to_f32, union_blend_width,
};

pub struct UnionLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UnionLensParameters {
    pub optics: EncodedOptics,
    pub blend: f32,
    pub extent_origin: [f32; 2],
    pub extent_size: [f32; 2],
    pub first: EncodedBox,
}

impl Program for UnionLens {
    type Parameters = UnionLensParameters;
    type Element = EncodedBox;
    type Reads = ReadsDestination;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxUnion<'members> {
    pub first: RoundedBox,
    pub rest: &'members [RoundedBox],
    pub spacing: NonNegativeScalar,
    pub extent: PixelRect,
}

impl UnionLens {
    pub fn call(
        optics: Optics,
        union: BoxUnion<'_>,
        blur: Option<DestinationBlur>,
    ) -> Result<ProgramCall<Self>, DrawError> {
        let reads = optics.reads(blur)?;
        let extent = union.extent;
        let parameters = UnionLensParameters {
            optics: optics.encoded()?,
            blend: narrow_f64_to_f32(union_blend_width(union.spacing))?,
            extent_origin: narrowed([extent.min_x(), extent.min_y()])?,
            extent_size: narrowed([extent.width(), extent.height()])?,
            first: EncodedBox::of(union.first)?,
        };
        let rest = (union.rest.iter())
            .map(|member| EncodedBox::of(*member))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ProgramCall::new(parameters, rest, reads))
    }
}

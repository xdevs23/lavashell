// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::{EncodedBox, narrowed};
use crate::lens::LensField;
use crate::optics::{EncodedOptics, Optics, refracted};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    DestinationBlur, DrawError, ExactField, NonNegativeScalar, PixelRect, Program, ProgramCall,
    ProgramError, ProgramSite, ReadsDestination, RoundedBox, WorkingPixel, narrow_f64_to_f32,
    program_error_from_draw, union_blend_width,
};

pub struct UnionLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct UnionLensParameters {
    optics: EncodedOptics,
    blend: f32,
    extent_origin: [f32; 2],
    extent_size: [f32; 2],
    first: EncodedBox,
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

pub(crate) fn refract_through_box_union(
    parameters: &UnionLensParameters,
    rest: &[EncodedBox],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, ProgramError> {
    let blend = f64::from(parameters.blend);
    let ([x, y], [width, height]) = (
        parameters.extent_origin.map(f64::from),
        parameters.extent_size.map(f64::from),
    );
    let extent = RoundedBox::sharp(
        PixelRect::from_origin_size(x, y, width, height).map_err(program_error_from_draw)?,
    );
    let first = parameters
        .first
        .decoded()
        .map_err(program_error_from_draw)?;
    let members = (rest.iter())
        .map(|member| member.decoded())
        .collect::<Result<Vec<_>, _>>()
        .map_err(program_error_from_draw)?;
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    let point = [x, y];
    let lens = LensField::of_union(
        LensField::of_box(first, point),
        members
            .iter()
            .map(|&member| LensField::of_box(member, point)),
        blend,
        LensField::of_box(extent, point),
    );
    let exact = ExactField::of_union(
        first.exact(point),
        members.iter().map(|member| member.exact(point)),
        blend,
        extent.exact(point),
    );
    refracted(parameters.optics, lens, exact.distance, site)
}

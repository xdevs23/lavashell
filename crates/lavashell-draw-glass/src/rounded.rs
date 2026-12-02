// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::EncodedBox;
use crate::lens::LensField;
use crate::optics::{EncodedOptics, Optics, refracted};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    DestinationBlur, DrawError, Program, ProgramCall, ProgramError, ProgramSite, ReadsDestination,
    RoundedBox, WorkingPixel, program_error_from_draw,
};

pub struct RoundedLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct RoundedLensParameters {
    optics: EncodedOptics,
    shape: EncodedBox,
}

impl Program for RoundedLens {
    type Parameters = RoundedLensParameters;
    type Element = ();
    type Reads = ReadsDestination;
}

impl RoundedLens {
    pub fn call(
        optics: Optics,
        shape: RoundedBox,
        blur: Option<DestinationBlur>,
    ) -> Result<ProgramCall<Self>, DrawError> {
        let reads = optics.reads(blur)?;
        let parameters = RoundedLensParameters {
            optics: optics.encoded()?,
            shape: EncodedBox::of(shape)?,
        };
        Ok(ProgramCall::new(parameters, [], reads))
    }
}

pub(crate) fn refract_through_rounded_box(
    parameters: &RoundedLensParameters,
    _no_elements: &[()],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, ProgramError> {
    let shape = parameters
        .shape
        .decoded()
        .map_err(program_error_from_draw)?;
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    refracted(
        parameters.optics,
        LensField::of_box(shape, [x, y]),
        shape.exact([x, y]).distance,
        site,
    )
}

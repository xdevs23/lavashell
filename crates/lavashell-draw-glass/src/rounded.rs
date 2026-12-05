// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::EncodedBox;
use crate::optics::{EncodedOptics, Optics};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    DestinationBlur, DrawError, Program, ProgramCall, ReadsDestination, RoundedBox,
};

pub struct RoundedLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct RoundedLensParameters {
    pub optics: EncodedOptics,
    pub shape: EncodedBox,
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

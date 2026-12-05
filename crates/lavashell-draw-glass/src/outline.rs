// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::narrowed;
use crate::optics::{EncodedOptics, Optics};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    ContourField, DestinationBlur, DrawError, NonNegativeScalar, Program, ProgramCall,
    ReadsDestination, narrow_f64_to_f32,
};

pub struct OutlineLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct OutlineLensParameters {
    pub optics: EncodedOptics,
    pub lens_radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EncodedSegment {
    pub start: [f32; 2],
    pub end: [f32; 2],
}

impl Program for OutlineLens {
    type Parameters = OutlineLensParameters;
    type Element = EncodedSegment;
    type Reads = ReadsDestination;
}

impl OutlineLens {
    pub fn call(
        optics: Optics,
        outline: &ContourField,
        lens_radius: NonNegativeScalar,
        blur: Option<DestinationBlur>,
    ) -> Result<ProgramCall<Self>, DrawError> {
        let reads = optics.reads(blur)?;
        let parameters = OutlineLensParameters {
            optics: optics.encoded()?,
            lens_radius: narrow_f64_to_f32(lens_radius.get())?,
        };
        let segments = (outline.outward_segments().iter())
            .map(|segment| {
                Ok(EncodedSegment {
                    start: narrowed(segment.start())?,
                    end: narrowed(segment.end())?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        Ok(ProgramCall::new(parameters, segments, reads))
    }
}

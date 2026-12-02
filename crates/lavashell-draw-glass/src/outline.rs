// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::narrowed;
use crate::lens::LensField;
use crate::optics::{EncodedOptics, Optics, refracted};
use bytemuck::{Pod, Zeroable};
use lavashell_draw::{
    ContourField, DestinationBlur, DrawError, FlatSegment, NonNegativeScalar, Program, ProgramCall,
    ProgramError, ProgramSite, ReadsDestination, WorkingPixel, narrow_f64_to_f32,
    program_error_from_draw,
};

pub struct OutlineLens;

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct OutlineLensParameters {
    optics: EncodedOptics,
    lens_radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct EncodedSegment {
    start: [f32; 2],
    end: [f32; 2],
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

pub(crate) fn refract_through_outline(
    parameters: &OutlineLensParameters,
    segments: &[EncodedSegment],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, ProgramError> {
    let outline = ContourField::of_outward_segments(
        (segments.iter())
            .map(|segment| {
                FlatSegment::new(segment.start.map(f64::from), segment.end.map(f64::from))
            })
            .collect::<Result<_, _>>()
            .map_err(program_error_from_draw)?,
    );
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    refracted(
        parameters.optics,
        LensField::of_contour(&outline, [x, y], f64::from(parameters.lens_radius)),
        outline.exact([x, y]).distance,
        site,
    )
}

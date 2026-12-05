// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_draw::{
    DrawError, Program, ProgramReads, ReadsCoverage, ReadsDestination, ReadsLayer, WorkingImage,
    WorkingPixel,
};

mod registry;
mod sites;

pub use registry::{ReferenceBindingFailure, ReferencePrograms, register_reference_program};
pub use sites::{CoverageSite, ProgramPlacement, ProgramSite};

pub type ReferenceBody<P> = fn(
    &<P as Program>::Parameters,
    &[<P as Program>::Element],
    &<<P as Program>::Reads as ReferenceReads>::Site<'_>,
) -> Result<WorkingPixel, DrawError>;

type InputReference<P> = fn(
    &<P as Program>::Parameters,
    &[<P as Program>::Element],
    &ProgramSite<'_>,
) -> Result<WorkingPixel, DrawError>;

type CoverageBody = Box<dyn Fn((u32, u32)) -> Result<WorkingPixel, DrawError>>;

type InputReadingBody = Box<dyn Fn((u32, u32), &WorkingImage) -> Result<WorkingPixel, DrawError>>;

pub enum BoundProgram {
    Coverage(CoverageBody),
    ReadingInput(InputReadingBody),
}

pub trait ReferenceReads: ProgramReads {
    type Site<'input>;

    fn bound<P: Program<Reads = Self>>(
        body: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram;
}

impl ReferenceReads for ReadsCoverage {
    type Site<'input> = CoverageSite;

    fn bound<P: Program<Reads = Self>>(
        body: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        BoundProgram::Coverage(Box::new(move |(x, y)| {
            body(&parameters, &elements, &CoverageSite { x, y, placement })
        }))
    }
}

impl ReferenceReads for ReadsDestination {
    type Site<'input> = ProgramSite<'input>;

    fn bound<P: Program<Reads = Self>>(
        body: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        bound_to_input::<P>(body, parameters, elements, placement)
    }
}

impl ReferenceReads for ReadsLayer {
    type Site<'input> = ProgramSite<'input>;

    fn bound<P: Program<Reads = Self>>(
        body: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        bound_to_input::<P>(body, parameters, elements, placement)
    }
}

fn bound_to_input<P: Program>(
    body: InputReference<P>,
    parameters: P::Parameters,
    elements: Vec<P::Element>,
    placement: ProgramPlacement,
) -> BoundProgram {
    BoundProgram::ReadingInput(Box::new(move |(x, y), input| {
        let site = ProgramSite {
            x,
            y,
            placement,
            input,
        };
        body(&parameters, &elements, &site)
    }))
}

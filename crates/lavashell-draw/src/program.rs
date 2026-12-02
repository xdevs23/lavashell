// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::geometry::{AffineTransform, PixelExtent};
use crate::scalar::{NonNegativeScalar, PositiveScalar};
use bytemuck::Pod;
use std::any::TypeId;
use std::fmt;
use std::sync::Arc;

mod error;
mod registry;

use registry::InputReference;

pub use error::{ProgramError, draw_error_from_program, program_error_from_draw};

pub use registry::{
    BoundProgram, CoverageBody, CoverageSite, InputReadingBody, ProgramBodies, ProgramLayer,
    ProgramPlacement, ProgramRegisteredTwice, ProgramSite, ReferenceBody, RegisteredProgram,
    register_program,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DestinationBlur {
    pub sigma: PositiveScalar,
    pub edge: BlurEdgeMode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadsDestination {
    pub reach: NonNegativeScalar,
    pub blur: Option<DestinationBlur>,
}

impl ReadsDestination {
    pub(crate) fn device_reach(
        self,
        transform: AffineTransform,
    ) -> Result<NonNegativeScalar, DrawError> {
        NonNegativeScalar::new(self.reach.get() * transform.largest_stretch())
    }

    pub(crate) fn reach_within(
        self,
        extent: PixelExtent,
        transform: AffineTransform,
    ) -> Result<f64, DrawError> {
        Ok(self.device_reach(transform)?.get() + blurred_reach(self.blur, extent)?)
    }
}

fn blurred_reach(blur: Option<DestinationBlur>, extent: PixelExtent) -> Result<f64, DrawError> {
    Ok(
        (blur.map(|blur| BlurPyramidPlan::plan(blur.sigma, blur.edge, extent)))
            .transpose()?
            .map_or(0.0, BlurPyramidPlan::reach),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceProgramRead {
    Coverage,
    Destination {
        reach: NonNegativeScalar,
        blur: Option<DestinationBlur>,
    },
}

impl DeviceProgramRead {
    pub(crate) fn destination_reach(self, extent: PixelExtent) -> Result<Option<f64>, DrawError> {
        match self {
            Self::Coverage => Ok(None),
            Self::Destination { reach, blur } => {
                Ok(Some(reach.get() + blurred_reach(blur, extent)?))
            }
        }
    }

    pub(crate) const fn blend(self) -> BlendMode {
        match self {
            Self::Coverage => BlendMode::SrcOver,
            Self::Destination { .. } => BlendMode::Src,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProgramInput {
    Absent,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadsCoverage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadsLayer;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgramRead {
    Coverage,
    Destination(ReadsDestination),
}

mod sealed {
    use super::{
        BoundProgram, Program, ProgramInput, ProgramPlacement, ProgramReads, ReferenceBody,
    };

    pub trait Reads {
        const INPUT: ProgramInput;

        fn bound<P: Program<Reads = Self>>(
            reference: ReferenceBody<P>,
            parameters: P::Parameters,
            elements: Vec<P::Element>,
            placement: ProgramPlacement,
        ) -> BoundProgram
        where
            Self: ProgramReads;
    }
}

pub trait ProgramReads: sealed::Reads + Copy + Send + Sync + 'static {
    type Site<'input>;
}

pub trait ReadsRegion: ProgramReads {
    fn read(self) -> ProgramRead;
}

impl ProgramReads for ReadsCoverage {
    type Site<'input> = CoverageSite;
}

impl sealed::Reads for ReadsCoverage {
    const INPUT: ProgramInput = ProgramInput::Absent;

    fn bound<P: Program<Reads = Self>>(
        reference: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        BoundProgram::Coverage(Box::new(move |(x, y)| {
            reference(&parameters, &elements, &CoverageSite { x, y, placement })
                .map_err(draw_error_from_program)
        }))
    }
}

impl ReadsRegion for ReadsCoverage {
    fn read(self) -> ProgramRead {
        ProgramRead::Coverage
    }
}

impl ProgramReads for ReadsDestination {
    type Site<'input> = ProgramSite<'input>;
}

impl sealed::Reads for ReadsDestination {
    const INPUT: ProgramInput = ProgramInput::Image;

    fn bound<P: Program<Reads = Self>>(
        reference: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        bound_to_input::<P>(reference, parameters, elements, placement)
    }
}

impl ReadsRegion for ReadsDestination {
    fn read(self) -> ProgramRead {
        ProgramRead::Destination(self)
    }
}

impl ProgramReads for ReadsLayer {
    type Site<'input> = ProgramSite<'input>;
}

impl sealed::Reads for ReadsLayer {
    const INPUT: ProgramInput = ProgramInput::Image;

    fn bound<P: Program<Reads = Self>>(
        reference: ReferenceBody<P>,
        parameters: P::Parameters,
        elements: Vec<P::Element>,
        placement: ProgramPlacement,
    ) -> BoundProgram {
        bound_to_input::<P>(reference, parameters, elements, placement)
    }
}

fn bound_to_input<P: Program>(
    reference: InputReference<P>,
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
        reference(&parameters, &elements, &site).map_err(draw_error_from_program)
    }))
}

pub trait Program: Send + Sync + 'static {
    type Parameters: Pod;
    type Element: Pod;
    type Reads: ProgramReads;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProgramId {
    name: &'static str,
    type_id: TypeId,
}

impl ProgramId {
    #[must_use]
    pub fn of<P: Program>() -> Self {
        Self {
            name: std::any::type_name::<P>(),
            type_id: TypeId::of::<P>(),
        }
    }
}

impl fmt::Display for ProgramId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name)
    }
}

pub struct ProgramCall<P: Program> {
    parameters: P::Parameters,
    elements: Arc<[P::Element]>,
    reads: P::Reads,
}

impl<P: Program> ProgramCall<P> {
    pub fn new(
        parameters: P::Parameters,
        elements: impl Into<Arc<[P::Element]>>,
        reads: P::Reads,
    ) -> Self {
        Self {
            parameters,
            elements: elements.into(),
            reads,
        }
    }
}

impl<P: Program> Clone for ProgramCall<P> {
    fn clone(&self) -> Self {
        Self {
            parameters: self.parameters,
            elements: Arc::clone(&self.elements),
            reads: self.reads,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ErasedProgramCall {
    program: ProgramId,
    parameters: Arc<[u8]>,
    elements: Arc<[u8]>,
}

impl<P: Program> From<&ProgramCall<P>> for ErasedProgramCall {
    fn from(call: &ProgramCall<P>) -> Self {
        Self {
            program: ProgramId::of::<P>(),
            parameters: bytemuck::bytes_of(&call.parameters).into(),
            elements: bytemuck::cast_slice(&call.elements).into(),
        }
    }
}

impl ErasedProgramCall {
    #[must_use]
    pub const fn program(&self) -> ProgramId {
        self.program
    }

    #[must_use]
    pub fn parameters(&self) -> &[u8] {
        &self.parameters
    }

    #[must_use]
    pub fn elements(&self) -> &[u8] {
        &self.elements
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegionProgramCall {
    call: ErasedProgramCall,
    read: ProgramRead,
}

impl<P: Program<Reads: ReadsRegion>> From<ProgramCall<P>> for RegionProgramCall {
    fn from(call: ProgramCall<P>) -> Self {
        Self {
            call: ErasedProgramCall::from(&call),
            read: call.reads.read(),
        }
    }
}

impl RegionProgramCall {
    #[must_use]
    pub const fn call(&self) -> &ErasedProgramCall {
        &self.call
    }

    #[must_use]
    pub const fn read(&self) -> ProgramRead {
        self.read
    }

    pub(crate) fn placed(
        &self,
        transform: AffineTransform,
    ) -> Result<PlacedProgramCall, DrawError> {
        let read = match self.read {
            ProgramRead::Coverage => DeviceProgramRead::Coverage,
            ProgramRead::Destination(reads) => DeviceProgramRead::Destination {
                reach: reads.device_reach(transform)?,
                blur: reads.blur,
            },
        };
        Ok(PlacedProgramCall {
            call: self.call.clone(),
            read,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedProgramCall {
    call: ErasedProgramCall,
    read: DeviceProgramRead,
}

impl PlacedProgramCall {
    #[must_use]
    pub const fn call(&self) -> &ErasedProgramCall {
        &self.call
    }

    #[must_use]
    pub const fn read(&self) -> DeviceProgramRead {
        self.read
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerProgramCall(ErasedProgramCall);

impl<P: Program<Reads = ReadsLayer>> From<ProgramCall<P>> for LayerProgramCall {
    fn from(call: ProgramCall<P>) -> Self {
        Self(ErasedProgramCall::from(&call))
    }
}

impl LayerProgramCall {
    #[must_use]
    pub const fn call(&self) -> &ErasedProgramCall {
        &self.0
    }
}

#[cfg(test)]
mod tests;

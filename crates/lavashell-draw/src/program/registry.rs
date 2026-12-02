// SPDX-License-Identifier: GPL-3.0-only
use super::{ErasedProgramCall, Program, ProgramError, ProgramId, ProgramInput, ProgramReads};
use crate::DrawError;
use crate::color::WorkingPixel;
use crate::geometry::{AffineTransform, VectorPoint};
use crate::image::WorkingImage;
use crate::scalar::ScalarError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct ProgramPlacement {
    local_from_device: AffineTransform,
    device_from_local: AffineTransform,
}

impl ProgramPlacement {
    pub fn new(local_from_device: AffineTransform) -> Result<Self, DrawError> {
        Ok(Self {
            local_from_device,
            device_from_local: local_from_device.inverse()?,
        })
    }

    fn local_at(self, x: u32, y: u32) -> Result<VectorPoint, ScalarError> {
        let centre = |pixel: u32| f64::from(pixel) + 0.5;
        let (x, y) = (self.local_from_device).apply(centre(x), centre(y));
        VectorPoint::new(x, y)
    }
}

pub struct ProgramSite<'input> {
    pub x: u32,
    pub y: u32,
    pub(super) placement: ProgramPlacement,
    pub(super) input: &'input WorkingImage,
}

impl ProgramSite<'_> {
    pub fn local(&self) -> Result<VectorPoint, ScalarError> {
        self.placement.local_at(self.x, self.y)
    }

    #[must_use]
    pub fn input(&self) -> WorkingPixel {
        self.input.pixel(self.x, self.y)
    }

    pub fn input_at(&self, local: VectorPoint) -> Result<WorkingPixel, ScalarError> {
        let (x, y) = (self.placement.device_from_local).apply(local.x(), local.y());
        self.input.sample_linear(x, y)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CoverageSite {
    pub x: u32,
    pub y: u32,
    pub(super) placement: ProgramPlacement,
}

impl CoverageSite {
    pub fn local(&self) -> Result<VectorPoint, ScalarError> {
        self.placement.local_at(self.x, self.y)
    }
}

pub type ReferenceBody<P> = fn(
    &<P as Program>::Parameters,
    &[<P as Program>::Element],
    &<<P as Program>::Reads as ProgramReads>::Site<'_>,
) -> Result<WorkingPixel, ProgramError>;

pub struct ProgramBodies<P: Program> {
    pub wgsl: &'static str,
    pub reference: ReferenceBody<P>,
}

impl<P: Program> Clone for ProgramBodies<P> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<P: Program> Copy for ProgramBodies<P> {}

pub type CoverageBody = Box<dyn Fn((u32, u32)) -> Result<WorkingPixel, DrawError>>;

pub type InputReadingBody =
    Box<dyn Fn((u32, u32), &WorkingImage) -> Result<WorkingPixel, DrawError>>;

pub(crate) type InputReference<P> = fn(
    &<P as Program>::Parameters,
    &[<P as Program>::Element],
    &ProgramSite<'_>,
) -> Result<WorkingPixel, ProgramError>;

pub enum BoundProgram {
    Coverage(CoverageBody),
    ReadingInput(InputReadingBody),
}

type ProgramBinder = Arc<
    dyn Fn(&ErasedProgramCall, ProgramPlacement) -> Result<BoundProgram, DrawError> + Send + Sync,
>;

#[derive(Clone)]
pub struct RegisteredProgram {
    wgsl: &'static str,
    input: ProgramInput,
    bind: ProgramBinder,
}

impl RegisteredProgram {
    fn of<P: Program>(ProgramBodies { wgsl, reference }: ProgramBodies<P>) -> Self {
        Self {
            wgsl,
            input: <P::Reads as super::sealed::Reads>::INPUT,
            bind: Arc::new(move |call, placement| {
                let (parameters, elements) = decode::<P>(call)?;
                Ok(<P::Reads as super::sealed::Reads>::bound::<P>(
                    reference, parameters, elements, placement,
                ))
            }),
        }
    }

    #[must_use]
    pub const fn wgsl(&self) -> &'static str {
        self.wgsl
    }

    #[must_use]
    pub const fn input(&self) -> ProgramInput {
        self.input
    }

    pub fn bind_reference(
        &self,
        call: &ErasedProgramCall,
        placement: ProgramPlacement,
    ) -> Result<BoundProgram, DrawError> {
        (self.bind)(call, placement)
    }
}

fn decode<P: Program>(
    call: &ErasedProgramCall,
) -> Result<(P::Parameters, Vec<P::Element>), DrawError> {
    let bytes = call.parameters();
    let parameters = bytemuck::try_pod_read_unaligned(bytes).map_err(|_size_mismatch| {
        DrawError::ProgramParameters {
            program: call.program(),
            expected: size_of::<P::Parameters>(),
            found: bytes.len(),
        }
    })?;
    let element_size = size_of::<P::Element>();
    let elements = (call.elements().chunks(element_size.max(1)))
        .map(bytemuck::try_pod_read_unaligned)
        .collect::<Result<_, _>>()
        .map_err(|_partial_element| DrawError::ProgramElements {
            program: call.program(),
            element_size,
            found: call.elements().len(),
        })?;
    Ok((parameters, elements))
}

impl fmt::Debug for RegisteredProgram {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        (formatter.debug_struct("RegisteredProgram"))
            .field("wgsl", &self.wgsl)
            .field("input", &self.input)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ProgramLayer {
    programs: BTreeMap<ProgramId, RegisteredProgram>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the program {program} is registered twice")]
pub struct ProgramRegisteredTwice {
    pub program: ProgramId,
}

impl NamesNextStep for ProgramRegisteredTwice {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

#[derive(Default)]
struct ProgramRegistrations {
    programs: ProgramLayer,
    registered_twice: Vec<ProgramId>,
}

impl ProgramLayer {
    pub fn registered_in(registered: &Store) -> Result<Self, ProgramRegisteredTwice> {
        let Some(registrations) = registered.get::<ProgramRegistrations>() else {
            return Ok(Self::default());
        };
        match registrations.registered_twice.first() {
            Some(&program) => Err(ProgramRegisteredTwice { program }),
            None => Ok(registrations.programs.clone()),
        }
    }

    #[must_use]
    pub fn contains<P: Program>(&self) -> bool {
        self.programs.contains_key(&ProgramId::of::<P>())
    }

    pub fn programs(&self) -> impl Iterator<Item = (ProgramId, &RegisteredProgram)> {
        (self.programs.iter()).map(|(id, program)| (*id, program))
    }

    pub fn program(&self, call: &ErasedProgramCall) -> Result<&RegisteredProgram, DrawError> {
        (self.programs.get(&call.program())).ok_or(DrawError::UnregisteredProgram {
            program: call.program(),
        })
    }
}

pub fn register_program<P: Program>(registered: &mut Store, bodies: ProgramBodies<P>) {
    let program = ProgramId::of::<P>();
    registered.layer(|registrations: &mut ProgramRegistrations| {
        match registrations.programs.programs.entry(program) {
            Entry::Occupied(_) => registrations.registered_twice.push(program),
            Entry::Vacant(slot) => {
                let _registered_program_is_not_needed = slot.insert(RegisteredProgram::of(bodies));
            }
        }
    });
}

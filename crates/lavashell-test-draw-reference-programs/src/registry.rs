// SPDX-License-Identifier: GPL-3.0-only
use super::{BoundProgram, ProgramPlacement, ReferenceBody, ReferenceReads};
use lavashell_draw::{ErasedProgramCall, Program, ProgramId, ProgramRegisteredTwice};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::sync::Arc;

type ReferenceBinder = Arc<
    dyn Fn(&ErasedProgramCall, ProgramPlacement) -> Result<BoundProgram, ReferenceBindingFailure>
        + Send
        + Sync,
>;

#[derive(Clone, Default)]
pub struct ReferencePrograms {
    binders: BTreeMap<ProgramId, ReferenceBinder>,
}

#[derive(Default)]
struct ReferenceRegistrations {
    programs: ReferencePrograms,
    registered_twice: Vec<ProgramId>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReferenceBindingFailure {
    #[error("the program {program} has no registered reference body")]
    Unregistered { program: ProgramId },
    #[error("a call of the program {program} holds {found} parameter bytes instead of {expected}")]
    Parameters {
        program: ProgramId,
        expected: usize,
        found: usize,
    },
    #[error(
        "a call of the program {program} holds {found} element bytes, not a whole number of {element_size} byte elements"
    )]
    PartialElement {
        program: ProgramId,
        element_size: usize,
        found: usize,
    },
}

impl NamesNextStep for ReferenceBindingFailure {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

impl ReferencePrograms {
    pub fn registered_in(registered: &Store) -> Result<Self, ProgramRegisteredTwice> {
        let Some(registrations) = registered.get::<ReferenceRegistrations>() else {
            return Ok(Self::default());
        };
        match registrations.registered_twice.first() {
            Some(&program) => Err(ProgramRegisteredTwice { program }),
            None => Ok(registrations.programs.clone()),
        }
    }

    pub fn bind(
        &self,
        call: &ErasedProgramCall,
        placement: ProgramPlacement,
    ) -> Result<BoundProgram, ReferenceBindingFailure> {
        let bind =
            (self.binders.get(&call.program())).ok_or(ReferenceBindingFailure::Unregistered {
                program: call.program(),
            })?;
        bind(call, placement)
    }
}

impl fmt::Debug for ReferencePrograms {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.binders.keys()).finish()
    }
}

pub fn register_reference_program<P: Program<Reads: ReferenceReads>>(
    registered: &mut Store,
    body: ReferenceBody<P>,
) {
    let program = ProgramId::of::<P>();
    let binder: ReferenceBinder = Arc::new(move |call, placement| {
        let (parameters, elements) = decode::<P>(call)?;
        Ok(P::Reads::bound::<P>(body, parameters, elements, placement))
    });
    registered.layer(|registrations: &mut ReferenceRegistrations| {
        match registrations.programs.binders.entry(program) {
            Entry::Occupied(_) => registrations.registered_twice.push(program),
            Entry::Vacant(slot) => {
                let _registered_binder_is_not_needed = slot.insert(binder);
            }
        }
    });
}

fn decode<P: Program>(
    call: &ErasedProgramCall,
) -> Result<(P::Parameters, Vec<P::Element>), ReferenceBindingFailure> {
    let bytes = call.parameters();
    let parameters = bytemuck::try_pod_read_unaligned(bytes).map_err(|_size_mismatch| {
        ReferenceBindingFailure::Parameters {
            program: call.program(),
            expected: size_of::<P::Parameters>(),
            found: bytes.len(),
        }
    })?;
    let element_size = size_of::<P::Element>();
    let elements = (call.elements().chunks(element_size.max(1)))
        .map(bytemuck::try_pod_read_unaligned)
        .collect::<Result<_, _>>()
        .map_err(|_partial_element| ReferenceBindingFailure::PartialElement {
            program: call.program(),
            element_size,
            found: call.elements().len(),
        })?;
    Ok((parameters, elements))
}

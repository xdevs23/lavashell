// SPDX-License-Identifier: GPL-3.0-only
use super::{Program, ProgramId, ProgramInput};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

#[derive(Clone, Copy, Debug)]
pub struct RegisteredProgram {
    wgsl: &'static str,
    input: ProgramInput,
}

impl RegisteredProgram {
    fn of<P: Program>(wgsl: &'static str) -> Self {
        Self {
            wgsl,
            input: <P::Reads as super::sealed::Reads>::INPUT,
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
}

pub fn register_program<P: Program>(registered: &mut Store, wgsl: &'static str) {
    let program = ProgramId::of::<P>();
    registered.layer(|registrations: &mut ProgramRegistrations| {
        match registrations.programs.programs.entry(program) {
            Entry::Occupied(_) => registrations.registered_twice.push(program),
            Entry::Vacant(slot) => {
                let _registered_program_is_not_needed =
                    slot.insert(RegisteredProgram::of::<P>(wgsl));
            }
        }
    });
}

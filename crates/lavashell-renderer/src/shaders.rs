// SPDX-License-Identifier: GPL-3.0-only
use crate::shader_fills::register_shader_fill;
use crate::source_filters::register_source_filter;
use lavashell_core::prelude::{ShaderFillId, Size, SourceFilterId};
use lavashell_draw::{
    Program, ProgramBodies, ProgramError, ReadsCoverage, ReadsLayer, register_program,
};
use lavashell_store::Store;
use std::sync::Arc;

type ShaderRegistration = Arc<dyn Fn(&mut Store) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Shaders {
    registrations: Vec<ShaderRegistration>,
}

impl Shaders {
    pub fn add_fill<P: Program<Reads = ReadsCoverage>>(
        &mut self,
        id: ShaderFillId,
        bodies: ProgramBodies<P>,
        decode: fn(&[f64], Size) -> Result<P::Parameters, ProgramError>,
    ) {
        self.registrations.push(Arc::new(move |registered| {
            register_program(registered, bodies);
            register_shader_fill::<P>(registered, id, decode);
        }));
    }

    pub fn add_source_filter<P: Program<Reads = ReadsLayer>>(
        &mut self,
        id: SourceFilterId,
        bodies: ProgramBodies<P>,
        decode: fn(&[f64]) -> Result<P::Parameters, ProgramError>,
    ) {
        self.registrations.push(Arc::new(move |registered| {
            register_program(registered, bodies);
            register_source_filter::<P>(registered, id, decode);
        }));
    }

    pub fn register_into(&self, registered: &mut Store) {
        for registration in &self.registrations {
            registration(registered);
        }
    }
}

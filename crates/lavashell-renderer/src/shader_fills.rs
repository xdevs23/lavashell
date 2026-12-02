// SPDX-License-Identifier: GPL-3.0-only
use crate::bridge::BridgeError;
use crate::program_registrations::ProgramRegistrations;
use lavashell_core::prelude::{ShaderFill, ShaderFillId, Size};
use lavashell_draw::{
    DrawError, Program, ProgramCall, ProgramError, ProgramLayer, ReadsCoverage, RegionProgramCall,
    draw_error_from_program,
};
use lavashell_store::Store;
use std::sync::Arc;

type FillDecoder = Arc<dyn Fn(&[f64], Size) -> Result<RegionProgramCall, DrawError> + Send + Sync>;

type FillRegistrations = ProgramRegistrations<ShaderFillId, FillDecoder>;

#[derive(Clone, Default)]
pub(crate) struct ShaderFills(FillRegistrations);

impl ShaderFills {
    pub fn registered_in(
        registered: &Store,
        programs: &ProgramLayer,
    ) -> Result<Self, crate::Error> {
        (FillRegistrations::registered_in(registered, programs))
            .map(Self)
            .map_err(crate::Error::DuplicateShaderFill)
    }

    pub fn program_call(
        &self,
        fill: &ShaderFill,
        size: Size,
    ) -> Result<RegionProgramCall, BridgeError> {
        let decode =
            (self.0.decoder(fill.id)).ok_or(BridgeError::UnregisteredShaderFill(fill.id))?;
        Ok(decode(&fill.parameters, size)?)
    }
}

pub(crate) fn register_shader_fill<P: Program<Reads = ReadsCoverage>>(
    registered: &mut Store,
    id: ShaderFillId,
    decode: fn(&[f64], Size) -> Result<P::Parameters, ProgramError>,
) {
    FillRegistrations::register::<P>(
        registered,
        id,
        Arc::new(move |parameters, size| {
            Ok(ProgramCall::<P>::new(
                decode(parameters, size).map_err(draw_error_from_program)?,
                [],
                ReadsCoverage,
            )
            .into())
        }),
    );
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::prelude::Size;
use crate::shaders::{
    Pod, Program, ProgramError, ProgramId, ReadsCoverage, ShaderFillId, Zeroable, narrow_f64_to_f32,
};
use lavashell_draw::{
    AffineTransform, DrawError, ErasedProgramCall, ProgramCall, ProgramLayer,
    ProgramRegisteredTwice, WorkingPixel,
};
use lavashell_renderer::{RecordedProgram, Shaders};
use lavashell_test_draw_reference::{
    BoundProgram, ProgramPlacement, ReferenceBindingFailure, ReferenceBody, ReferencePrograms,
    register_reference_program,
};

#[derive(Debug, thiserror::Error)]
enum ShaderTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Program(#[from] ProgramError),
    #[error(transparent)]
    Programs(#[from] ProgramRegisteredTwice),
    #[error(transparent)]
    Binding(#[from] ReferenceBindingFailure),
    #[error("the ripple program reads the image below it")]
    ReadsInput,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[bytemuck(crate = "crate::shaders")]
#[repr(C)]
struct RippleParameters {
    tint: f32,
    alpha: f32,
}

struct Ripple;

impl Program for Ripple {
    type Parameters = RippleParameters;
    type Element = ();
    type Reads = ReadsCoverage;
}

const RIPPLE_REFERENCE: ReferenceBody<Ripple> = |parameters, _no_elements, _site| {
    Ok(WorkingPixel::new(
        [f64::from(parameters.tint * parameters.alpha); 4],
    )?)
};

const RIPPLE_WGSL: &str = "fn run_program(local: vec2<f32>) -> vec4<f32> { return vec4<f32>(program_parameter(0u) * program_parameter(1u)); }";

fn decode_ripple(
    parameters: &[f64],
    _size_is_not_read: Size,
) -> Result<RippleParameters, ProgramError> {
    match parameters {
        &[tint, alpha] => Ok(RippleParameters {
            tint: narrow_f64_to_f32(tint)?,
            alpha: narrow_f64_to_f32(alpha)?,
        }),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Ripple>(),
            2,
            parameters.len(),
        )),
    }
}

#[test]
fn the_store_registers_every_program_the_renderer_records() -> Result<(), ProgramRegisteredTwice> {
    let programs = ProgramLayer::registered_in(&registered_store())?;
    let unregistered: Vec<RecordedProgram> = (RecordedProgram::ALL.into_iter())
        .filter(|program| !program.is_registered_in(&programs))
        .collect();
    assert_eq!(unregistered, []);
    Ok(())
}

#[test]
fn a_shader_fill_with_parameters_of_its_own_draws_them_through_the_programs_of_the_platform()
-> Result<(), ShaderTestFailure> {
    let mut shaders = Shaders::default();
    shaders.add_fill::<Ripple>(ShaderFillId(1), RIPPLE_WGSL, decode_ripple);
    let mut registered = registered_store();
    shaders.register_into(&mut registered);
    register_reference_program::<Ripple>(&mut registered, RIPPLE_REFERENCE);
    let parameters = decode_ripple(&[0.5, 0.25], Size::ZERO)?;
    let call = ErasedProgramCall::from(&ProgramCall::<Ripple>::new(parameters, [], ReadsCoverage));
    assert!(ProgramLayer::registered_in(&registered)?.contains::<Ripple>());
    let references = ReferencePrograms::registered_in(&registered)?;
    let placement = ProgramPlacement::new(AffineTransform::IDENTITY)?;
    let BoundProgram::Coverage(ripple) = references.bind(&call, placement)? else {
        return Err(ShaderTestFailure::ReadsInput);
    };
    assert_eq!(ripple((0, 0))?.channels(), [0.125; 4]);
    Ok(())
}

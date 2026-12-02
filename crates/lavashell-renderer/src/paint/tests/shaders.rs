// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, assert_near, leaf, premultiplied, rect, tree};
use crate::Shaders;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::shape::{Corners, RoundedRect};
use lavashell_draw::{
    Program, ProgramBodies, ProgramError, ProgramId, ProgramRegisteredTwice, ReadsCoverage,
    ReadsLayer, WorkingPixel, narrow_f64_to_f32,
};

struct Tint;

impl Program for Tint {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

struct Glow;

impl Program for Glow {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

struct Fade;

impl Program for Fade {
    type Parameters = [f32; 1];
    type Element = ();
    type Reads = ReadsLayer;
}

const TINTED: ShaderFillId = ShaderFillId(11);
const FADED: SourceFilterId = SourceFilterId(12);

fn decode_tint(parameters: &[f64], _size_is_not_read: Size) -> Result<[f32; 4], ProgramError> {
    match parameters {
        &[red, green, blue, alpha] => Ok([
            narrow_f64_to_f32(red * alpha)?,
            narrow_f64_to_f32(green * alpha)?,
            narrow_f64_to_f32(blue * alpha)?,
            narrow_f64_to_f32(alpha)?,
        ]),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Tint>(),
            4,
            parameters.len(),
        )),
    }
}

fn decode_fade(parameters: &[f64]) -> Result<[f32; 1], ProgramError> {
    match parameters {
        &[amount] => Ok([narrow_f64_to_f32(amount)?]),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Fade>(),
            1,
            parameters.len(),
        )),
    }
}

fn add_tint(shaders: &mut Shaders) {
    shaders.add_fill(
        TINTED,
        ProgramBodies::<Tint> {
            wgsl: "",
            reference: |tint, _no_elements, _site| Ok(WorkingPixel::new(tint.map(f64::from))?),
        },
        decode_tint,
    );
}

fn add_glow(shaders: &mut Shaders, id: ShaderFillId) {
    shaders.add_fill(
        id,
        ProgramBodies::<Glow> {
            wgsl: "",
            reference: |glow, _no_elements, _site| Ok(WorkingPixel::new(glow.map(f64::from))?),
        },
        decode_tint,
    );
}

fn add_fade(shaders: &mut Shaders) {
    shaders.add_source_filter(
        FADED,
        ProgramBodies::<Fade> {
            wgsl: "",
            reference: |&[amount], _no_elements, site| {
                let input = site.input().channels();
                Ok(WorkingPixel::new(
                    input.map(|channel| channel * f64::from(amount)),
                )?)
            },
        },
        decode_fade,
    );
}

fn tinted_and_faded_cards() -> Vec<DrawCommand> {
    let card = DrawCommand::Fill {
        shape: rect(24.0, 4.0, 10.0, 10.0).into(),
        brush: Color::WHITE.into(),
    };
    vec![
        DrawCommand::ShaderFill {
            shape: RoundedRect::new(rect(4.0, 4.0, 10.0, 10.0), Corners::all(Dp::ZERO)),
            fill: ShaderFill {
                id: TINTED,
                parameters: vec![0.0, 0.0, 1.0, 0.5],
            },
        },
        DrawCommand::EffectLayer {
            bounds: rect(20.0, 0.0, 20.0, 30.0),
            blend: BlendMode::SourceOver,
            blur: NonNegativeDp::ZERO,
            filter: Some(SourceFilter {
                id: FADED,
                parameters: vec![0.25],
                outset: NonNegativeDp::ZERO,
            }),
        },
        card,
        DrawCommand::Restore,
    ]
}

#[test]
fn shaders_register_the_programs_and_the_decoders_of_their_fills_and_source_filters()
-> Result<(), TestError> {
    let mut shaders = Shaders::default();
    add_tint(&mut shaders);
    add_fade(&mut shaders);
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        shaders.register_into(registered);
        Ok(())
    })?;
    screen.paint_all(&tree([leaf(1, None, tinted_and_faded_cards())?])?)?;
    assert_near(screen.pixel(8, 8), WorkingPixel::new([0.0, 0.0, 0.5, 0.5])?);
    assert_near(screen.pixel(28, 8), premultiplied(Color::WHITE, 0.25)?);
    assert_eq!(screen.pixel(16, 8), WorkingPixel::TRANSPARENT);
    Ok(())
}

#[test]
fn a_shader_fill_added_twice_builds_no_painter() {
    let mut shaders = Shaders::default();
    add_tint(&mut shaders);
    add_glow(&mut shaders, TINTED);
    let built = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        shaders.register_into(registered);
        Ok(())
    });
    let failure = built.err();
    assert!(
        matches!(
            failure,
            Some(TestError::Renderer(crate::Error::DuplicateShaderFill(
                TINTED
            )))
        ),
        "{failure:?}"
    );
}

#[test]
fn two_shader_fills_of_one_program_with_other_wgsl_build_no_painter() {
    let mut shaders = Shaders::default();
    add_tint(&mut shaders);
    shaders.add_fill(
        ShaderFillId(13),
        ProgramBodies::<Tint> {
            wgsl: "fn run_program(local: vec2<f32>) -> vec4<f32> { return vec4<f32>(1.0); }",
            reference: |_tint, _no_elements, _site| Ok(WorkingPixel::new([1.0; 4])?),
        },
        decode_tint,
    );
    let built = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        shaders.register_into(registered);
        Ok(())
    });
    let failure = built.err();
    assert!(
        matches!(
            failure,
            Some(TestError::Renderer(crate::Error::ReadPrograms(
                ProgramRegisteredTwice { program }
            ))) if program == ProgramId::of::<Tint>()
        ),
        "{failure:?}"
    );
}

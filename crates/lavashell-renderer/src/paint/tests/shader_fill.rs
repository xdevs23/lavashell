// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, assert_near, leaf, rect, tree};
use crate::failure::DrawFailure;
use crate::shader_fills::register_shader_fill;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::shape::{Corners, RoundedRect};
use lavashell_draw::{
    Program, ProgramBodies, ProgramError, ProgramId, ReadsCoverage, WorkingPixel,
    narrow_f64_to_f32, register_program,
};
use lavashell_store::Store;

struct Ramp;

impl Program for Ramp {
    type Parameters = [f32; 3];
    type Element = ();
    type Reads = ReadsCoverage;
}

const RAMP: ShaderFillId = ShaderFillId(4);

fn decode_ramp(parameters: &[f64], size: Size) -> Result<[f32; 3], ProgramError> {
    match parameters {
        &[alpha] => Ok([
            narrow_f64_to_f32(size.width.get())?,
            narrow_f64_to_f32(size.height.get())?,
            narrow_f64_to_f32(alpha)?,
        ]),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Ramp>(),
            1,
            parameters.len(),
        )),
    }
}

fn ramp_at(x: f64, y: f64, [width, height, alpha]: [f32; 3]) -> [f64; 4] {
    let alpha = f64::from(alpha);
    [x / f64::from(width), y / f64::from(height), 0.5, 1.0].map(|channel| channel * alpha)
}

fn register_ramp(registered: &mut Store) {
    register_shader_fill::<Ramp>(registered, RAMP, decode_ramp);
    register_program(
        registered,
        ProgramBodies::<Ramp> {
            wgsl: "",
            reference: |&parameters, _no_elements, site| {
                let local = site.local()?;
                Ok(WorkingPixel::new(ramp_at(
                    local.x(),
                    local.y(),
                    parameters,
                ))?)
            },
        },
    );
}

fn ramp(alpha: f64) -> ShaderFill {
    ShaderFill {
        id: RAMP,
        parameters: vec![alpha],
    }
}

fn shader_fill(shape: Rect, corners: Dp, fill: ShaderFill) -> DrawCommand {
    DrawCommand::ShaderFill {
        shape: RoundedRect::new(shape, Corners::all(corners)),
        fill,
    }
}

fn ramp_screen() -> Result<Screen, TestError> {
    Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_ramp(registered);
        Ok(())
    })
}

fn expected(x: u32, y: u32, origin: (f64, f64), coverage: f64) -> Result<WorkingPixel, TestError> {
    let local = (f64::from(x) + 0.5 - origin.0, f64::from(y) + 0.5 - origin.1);
    let channels = ramp_at(local.0, local.1, [20.0, 16.0, 1.0]);
    Ok(WorkingPixel::new(
        channels.map(|channel| channel * coverage),
    )?)
}

#[test]
fn a_shader_fill_runs_its_program_from_the_corner_of_its_shape_in_one_pass() -> Result<(), TestError>
{
    let mut screen = ramp_screen()?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![shader_fill(card, Dp::ZERO, ramp(1.0))],
    )?])?)?;
    assert_near(screen.pixel(12, 9), expected(12, 9, (10.0, 6.0), 1.0)?);
    assert_near(screen.pixel(28, 20), expected(28, 20, (10.0, 6.0), 1.0)?);
    assert_eq!(screen.pixel(9, 9), WorkingPixel::TRANSPARENT);
    assert_eq!(screen.plan.offscreen_target_count(), 0);
    Ok(())
}

#[test]
fn a_faded_shader_fill_keeps_to_its_rounded_corners_in_one_pass() -> Result<(), TestError> {
    let mut screen = ramp_screen()?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    let commands = vec![
        DrawCommand::Opacity(0.5),
        shader_fill(card, Dp::new(6.0), ramp(1.0)),
        DrawCommand::Restore,
    ];
    screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
    assert_near(screen.pixel(18, 14), expected(18, 14, (10.0, 6.0), 0.5)?);
    assert_eq!(screen.pixel(10, 6), WorkingPixel::TRANSPARENT);
    assert_eq!(screen.plan.offscreen_target_count(), 0);
    Ok(())
}

#[test]
fn a_clipped_shader_fill_leaves_the_pixels_outside_its_clip() -> Result<(), TestError> {
    let mut screen = ramp_screen()?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    let commands = vec![
        DrawCommand::Save,
        DrawCommand::Clip {
            rect: rect(0.0, 0.0, 24.0, 30.0),
            corners: Corners::all(Dp::ZERO).into(),
        },
        shader_fill(card, Dp::ZERO, ramp(1.0)),
        DrawCommand::Restore,
    ];
    screen.paint_all(&tree([leaf(1, None, commands)?])?)?;
    assert_near(screen.pixel(18, 14), expected(18, 14, (10.0, 6.0), 1.0)?);
    assert_eq!(screen.pixel(26, 14), WorkingPixel::TRANSPARENT);
    assert_eq!(screen.plan.offscreen_target_count(), 0);
    Ok(())
}

#[test]
fn a_shader_fill_that_names_no_registered_program_is_left_out_with_its_failure()
-> Result<(), TestError> {
    let mut screen = ramp_screen()?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    let unregistered = ShaderFill {
        id: ShaderFillId(9),
        parameters: vec![1.0],
    };
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![shader_fill(card, Dp::ZERO, unregistered)],
    )?])?)?;
    assert_eq!(screen.pixel(15, 10), WorkingPixel::TRANSPARENT);
    assert_eq!(
        (screen.painter)
            .take_draw_failures()
            .count(DrawFailure::UnregisteredShaderFill),
        1
    );
    Ok(())
}

#[test]
fn a_shader_fill_whose_parameters_do_not_decode_is_left_out() -> Result<(), TestError> {
    let mut screen = ramp_screen()?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    let malformed = ShaderFill {
        id: RAMP,
        parameters: vec![1.0, 2.0],
    };
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![shader_fill(card, Dp::ZERO, malformed)],
    )?])?)?;
    assert_eq!(screen.pixel(15, 10), WorkingPixel::TRANSPARENT);
    Ok(())
}

#[test]
fn a_shader_fill_registered_twice_builds_no_painter() {
    let built = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_ramp(registered);
        register_shader_fill::<Ramp>(registered, RAMP, decode_ramp);
        Ok(())
    });
    assert!(matches!(
        built,
        Err(TestError::Renderer(crate::Error::DuplicateShaderFill(RAMP)))
    ));
}

#[test]
fn a_shader_fill_whose_program_is_not_registered_is_left_out() -> Result<(), TestError> {
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_shader_fill::<Ramp>(registered, RAMP, decode_ramp);
        Ok(())
    })?;
    let card = rect(10.0, 6.0, 20.0, 16.0);
    screen.paint_all(&tree([leaf(
        1,
        None,
        vec![shader_fill(card, Dp::ZERO, ramp(1.0))],
    )?])?)?;
    assert_eq!(screen.pixel(15, 10), WorkingPixel::TRANSPARENT);
    assert_eq!(
        (screen.painter)
            .take_draw_failures()
            .count(DrawFailure::UnregisteredShaderFill),
        1
    );
    Ok(())
}

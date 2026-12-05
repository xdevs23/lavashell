// SPDX-License-Identifier: GPL-3.0-only
use super::{SIXTY_HERTZ, TestError, TestResult, app};
use crate::{HostBackend, HostScript, ScriptedSetup, TestPlatform};
use lavashell_core::effects::{ShaderFill, ShaderFillId};
use lavashell_core::prelude::{Density, Dp, DpExt, Modifier, Rect, Size};
use lavashell_core::shape::{Corners, RoundedRect};
use lavashell_draw::{
    OutputColorSpace, PixelExtent, Program, ProgramError, ProgramId, ReadsCoverage, WorkingImage,
    WorkingPixel, narrow_f64_to_f32,
};
use lavashell_draw_image::{EncodedImage, LargestImage};
use lavashell_renderer::DrawFailures;
use lavashell_runtime::run;
use lavashell_test_draw_reference::{encode_png, register_reference_program};
use std::cell::RefCell;
use std::rc::Rc;

const WASH: ShaderFillId = ShaderFillId(1);
const OPAQUE_BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

struct Wash;

impl Program for Wash {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

fn decode_wash(parameters: &[f64], _size_is_not_read: Size) -> Result<[f32; 4], ProgramError> {
    match parameters {
        &[red, green, blue, alpha] => Ok([
            narrow_f64_to_f32(red)?,
            narrow_f64_to_f32(green)?,
            narrow_f64_to_f32(blue)?,
            narrow_f64_to_f32(alpha)?,
        ]),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Wash>(),
            4,
            parameters.len(),
        )),
    }
}

fn decoded(png: &[u8]) -> Result<WorkingImage, TestError> {
    let encoded = EncodedImage::read(png)?;
    let size = encoded.size();
    let largest = LargestImage {
        side: size.width.max(size.height),
    };
    Ok(encoded.decode(size, largest)?)
}

fn shown_at(
    (x, y): (u32, u32),
    color_space: OutputColorSpace,
    pixel: WorkingPixel,
) -> Result<WorkingPixel, TestError> {
    let extent = PixelExtent::new(x + 1, y + 1)?;
    let image = WorkingImage::from_pixels(extent, vec![pixel; extent.pixel_count()])?;
    Ok(decoded(&encode_png(&image, color_space)?)?.pixel(x, y))
}

#[test]
fn an_app_run_on_the_test_platform_draws_its_shader_fill_through_the_program_it_registered()
-> TestResult {
    let square = RoundedRect::new(
        Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp()),
        Corners::all(Dp::ZERO),
    );
    let reported = Rc::new(RefCell::new(Vec::<DrawFailures>::new()));
    let observed = Rc::clone(&reported);
    let app = app(move |ui| {
        ui.canvas(Size::new(10.dp(), 10.dp()), Modifier::new(), move |d| {
            d.shader_fill(
                square,
                ShaderFill {
                    id: WASH,
                    parameters: OPAQUE_BLUE.to_vec(),
                },
            );
        });
    })?
    .shader_fill::<Wash>(
        WASH,
        "fn run_program(local: vec2<f32>) -> vec4<f32> { return vec4<f32>(program_parameter(0u), program_parameter(1u), program_parameter(2u), program_parameter(3u)); }",
        decode_wash,
    )
    .frame_observer(move |report| {
        (observed.borrow_mut()).extend(report.submission.map(|shown| shown.draw_failures));
    });
    let script = HostScript::new(Density::ONE).record_until_rest(SIXTY_HERTZ);
    let mut registered = crate::registered_store();
    register_reference_program::<Wash>(&mut registered, |&color, _no_elements, _site| {
        Ok(WorkingPixel::new(color.map(f64::from))?)
    });

    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<HostBackend>>(app, registered, |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    let frames = frames?;

    let first = (frames.frames().first()).ok_or(TestError::NoFrame)?;
    let washed = shown_at((5, 5), first.color_space, WorkingPixel::new(OPAQUE_BLUE)?)?;
    assert_eq!(decoded(&first.png)?.pixel(5, 5), washed);
    let failures = reported.take();
    assert_eq!(failures.first().map(DrawFailures::total), Some(0));
    Ok(())
}

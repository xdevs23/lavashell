// SPDX-License-Identifier: GPL-3.0-only
use super::captured_frames::capturing;
use super::*;
use lavashell_core::effects::{ShaderFill, ShaderFillId};
use lavashell_core::shape::{Corners, RoundedRect};
use lavashell_draw::{
    DrawError, Program, ProgramBodies, ProgramError, ProgramId, ReadsCoverage, narrow_f64_to_f32,
};
use lavashell_renderer::{DrawFailure, Shaders};
use lavashell_store::{ProbeFailure, SelectionError};

struct Tint;

impl Program for Tint {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

const TINT: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(program_parameter(0u), program_parameter(1u), program_parameter(2u), 1.0);
}
";

const TINTED: ShaderFillId = ShaderFillId(3);

fn decode_tint(parameters: &[f64], _size_is_not_read: Size) -> Result<[f32; 4], ProgramError> {
    match parameters {
        &[red, green, blue] => Ok([
            narrow_f64_to_f32(red)?,
            narrow_f64_to_f32(green)?,
            narrow_f64_to_f32(blue)?,
            1.0,
        ]),
        _ => Err(ProgramError::parameters(
            ProgramId::of::<Tint>(),
            3,
            parameters.len(),
        )),
    }
}

fn registered_with_tint(wgsl: &'static str) -> Store {
    let mut shaders = Shaders::default();
    shaders.add_fill(
        TINTED,
        ProgramBodies::<Tint> {
            wgsl,
            reference: |&[red, green, blue, alpha], _no_elements, _site| {
                Ok(WorkingPixel::new([red, green, blue, alpha].map(f64::from))?)
            },
        },
        decode_tint,
    );
    let mut registered = registered();
    shaders.register_into(&mut registered);
    registered
}

fn tinted_card(id: ShaderFillId, [red, green, blue]: [f64; 3]) -> Result<SceneSnapshot, TestError> {
    let card = DrawCommand::ShaderFill {
        shape: RoundedRect::new(
            Rect::new(Dp::new(5.0), Dp::new(5.0), Dp::new(20.0), Dp::new(15.0)),
            Corners::all(Dp::new(4.0)),
        ),
        fill: ShaderFill {
            id,
            parameters: vec![red, green, blue],
        },
    };
    Ok(tree_with_leaf([card])?.snapshot())
}

fn attached_state(registered: &Store) -> Result<RendererState<NoControl>, TestError> {
    let mut state =
        RendererState::new(&HeadlessPresentation::with_surfaces(), registered, &setup())?;
    state.attach(Attach {
        surface: surface()?,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: NoControl,
    })?;
    Ok(state)
}

fn assert_tinted(drawn: &WorkingImage, [red, green, blue]: [f64; 3]) {
    let inside = drawn.pixel(14, 12).channels();
    let near = (inside.into_iter().zip([red, green, blue, 1.0]))
        .all(|(drawn, expected)| (drawn - expected).abs() <= WORKING_STEP_PER_WRITE * 2.0);
    assert!(near, "{inside:?} is not near {red}, {green}, {blue}");
}

#[test]
fn a_renderer_draws_a_shader_fill_of_the_app_and_redraws_it_with_new_parameters()
-> Result<(), TestError> {
    let registered = registered_with_tint(TINT);
    let mut state = attached_state(&registered)?;
    let captured = capturing(&mut state, &registered)?;
    let surface_state = SurfaceState::default();
    for (sequence, tint) in [(1, [0.25, 0.5, 0.75]), (2, [0.75, 0.25, 0.5])] {
        let card = tinted_card(TINTED, tint)?;
        let drawn = state.draw(surface()?, frame(sequence, &surface_state), &card)?;
        assert_eq!(drawn.outcome, FrameOutcome::Shown);
        assert_eq!(drawn.draw_failures.total(), 0);
        assert_tinted(&captured.last()?, tint);
    }
    Ok(())
}

#[test]
fn a_renderer_counts_a_shader_fill_no_shader_registered_and_leaves_it_out() -> Result<(), TestError>
{
    let mut state = attached_state(&registered_with_tint(TINT))?;
    let surface_state = SurfaceState::default();
    let unregistered = tinted_card(ShaderFillId(4), [0.25, 0.5, 0.75])?;
    let drawn = state.draw(surface()?, frame(1, &surface_state), &unregistered)?;
    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(
        drawn
            .draw_failures
            .count(DrawFailure::UnregisteredShaderFill),
        1
    );
    Ok(())
}

#[test]
fn a_renderer_with_a_shader_that_does_not_compile_fails_to_start_with_the_failure_of_its_backend() {
    let started = RendererState::<NoControl>::new(
        &HeadlessPresentation::with_surfaces(),
        &registered_with_tint("fn run_program(local: vec2<f32>) -> vec4<f32> { return tint; }"),
        &setup(),
    );
    let failure = started.err();
    let probed = match &failure {
        Some(StateError::SelectDrawBackend(SelectionError::NoneAvailable { failures })) => {
            failures.as_slice()
        }
        _ => &[],
    };
    assert!(
        matches!(
            probed,
            [ProbeFailure {
                name: lavashell_draw_vulkan::BACKEND_NAME,
                error: DrawError::BackendFailed {
                    backend: lavashell_draw_vulkan::BACKEND_NAME,
                    ..
                },
            }]
        ),
        "{failure:?}"
    );
}

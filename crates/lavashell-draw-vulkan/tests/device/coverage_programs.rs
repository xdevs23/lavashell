// SPDX-License-Identifier: GPL-3.0-only
use super::programs::registered_programs;
use super::{
    DualSourceBlending, PARITY_SPACE, VulkanTestFailure, draw_planned, on_test_device, parity_on,
    record, rounded, with_test_device, working_excess, working_of,
};
use lavashell_draw::{
    AffineTransform, CanvasBackend, DrawError, ExecutionPlan, FrameDraft, FramePlanner,
    FrameSession, Group, HostTarget, LeafDraft, Paint, PixelExtent, Program, ProgramBodies,
    ProgramCall, ReadbackRequest, ReadsCoverage, RoundedRect, UnitInterval, WorkingColor,
    WorkingImage, WorkingPixel, register_program,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision, WriteCounts};
use lavashell_store::Store;

struct Ripples;

impl Program for Ripples {
    type Parameters = [f32; 3];
    type Element = ();
    type Reads = ReadsCoverage;
}

const RIPPLES: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    let phase = program_parameter(0u);
    let frequency = program_parameter(1u);
    let wave = 0.5 + 0.5 * sin(local.x * frequency + local.y * frequency * 0.5 + phase);
    return vec4<f32>(0.2 + 0.6 * wave, 0.3, 0.9 - 0.6 * wave, 1.0) * program_parameter(2u);
}
";

pub(super) fn register(registered: &mut Store) {
    register_program(
        registered,
        ProgramBodies::<Ripples> {
            wgsl: RIPPLES,
            reference: |&[phase, frequency, alpha], _no_elements, site| {
                let local = site.local()?;
                let (phase, frequency) = (f64::from(phase), f64::from(frequency));
                let turn = local.x() * frequency + local.y() * frequency * 0.5 + phase;
                let wave = 0.5 + 0.5 * turn.sin();
                let alpha = f64::from(alpha);
                Ok(WorkingPixel::new(
                    [0.2 + 0.6 * wave, 0.3, 0.9 - 0.6 * wave, 1.0].map(|channel| channel * alpha),
                )?)
            },
        },
    );
}

fn ripples(phase: f32, alpha: f32) -> ProgramCall<Ripples> {
    ProgramCall::new([phase, 0.35, alpha], [], ReadsCoverage)
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

const EXTENT: [u32; 2] = [72, 64];

fn wallpaper() -> Result<RoundedRect, DrawError> {
    rounded([4.0, 4.0, 44.0, 36.0], 9.5)
}

fn record_wallpaper(draft: &mut FrameDraft<'_>, phase: f32) -> Result<(), DrawError> {
    draft.clear(WorkingColor::from_srgb_u8(18, 22, 30, 255));
    let stripes = (0..9)
        .map(|stripe| {
            let left = f64::from(stripe) * 8.0;
            rounded([left, 0.0, left + 4.0, 64.0], 0.0)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let wallpaper = wallpaper()?;
    let veil = rounded([30.0, 20.0, 68.0, 44.0], 6.0)?;
    let faded = rounded([6.0, 42.0, 30.0, 60.0], 4.0)?;
    let clip = rounded([36.0, 46.0, 70.0, 62.0], 5.0)?;
    let turned = rounded([0.0, 0.0, 30.0, 14.0], 3.0)?;
    let turn = AffineTransform::translation(40.0, 44.0)?.concat(AffineTransform::rotation(0.3)?)?;
    let fade = Group::with_opacity(UnitInterval::new(0.55)?);
    draft.draw(|leaf| {
        for (at, stripe) in stripes.iter().enumerate() {
            let shade = if at % 2 == 0 { 230 } else { 60 };
            leaf.fill_rounded_rect(*stripe, solid(shade, 250 - shade, 110, 255));
        }
        leaf.run_program(wallpaper, ripples(phase, 1.0));
        leaf.run_program(veil, ripples(1.0, 0.5));
        leaf.grouped(fade, |inside| inside.run_program(faded, ripples(2.0, 1.0)));
        leaf.clipped(clip, |clipped| {
            clipped.transformed(turn, |placed| {
                placed.run_program(turned, ripples(-0.5, 0.8));
            });
        });
    });
    Ok(())
}

#[test]
fn vulkan_draws_coverage_programs_over_rounded_clipped_faded_and_turned_regions_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let [width, height] = EXTENT;
    for dual_source in DualSourceBlending::ALL {
        on_test_device(dual_source, |test_device| {
            let mut session = FrameSession::default();
            let mut draft = session.begin(PixelExtent::new(width, height)?);
            record_wallpaper(&mut draft, 0.7)?;
            let scene = draft.finish_borrowed();
            assert_eq!(
                FramePlanner::default()
                    .plan(scene)?
                    .offscreen_target_count(),
                0
            );
            parity_on(test_device, scene)?.assert_within_bounds(&format!(
                "coverage programs with {dual_source:?} dual source"
            ));
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn vulkan_draws_coverage_programs_between_fills_in_their_passes_with_one_more_draw()
-> Result<(), VulkanTestFailure> {
    let [width, height] = EXTENT;
    let extent = PixelExtent::new(width, height)?;
    let cards = [[2.0, 2.0], [36.0, 2.0], [2.0, 32.0], [36.0, 32.0]]
        .map(|[left, top]| rounded([left, top, left + 30.0, top + 26.0], 6.0));
    let [first, second, third, fourth] = cards;
    let [first, second, third, fourth] = [first?, second?, third?, fourth?];
    let drawn = |paint_region: &dyn Fn(&mut LeafDraft, RoundedRect)| {
        with_test_device(|test_device| {
            let mut session = FrameSession::default();
            let scene = record(&mut session, extent, |draft| {
                draft.draw(|leaf| {
                    leaf.fill_rounded_rect(first, solid(60, 110, 240, 255));
                    paint_region(leaf, second);
                    leaf.fill_rounded_rect(third, solid(240, 90, 60, 120));
                    paint_region(leaf, fourth);
                });
            });
            draw_planned(&mut test_device.backend, scene, PARITY_SPACE)
        })
    };
    let (filled_plan, filled) =
        drawn(&|leaf, region| leaf.fill_rounded_rect(region, solid(90, 200, 160, 255)))?;
    let (programmed_plan, programmed) =
        drawn(&|leaf, region| leaf.run_program(region, ripples(0.0, 1.0)))?;
    assert_eq!(filled_plan.offscreen_target_count(), 0);
    assert_eq!(programmed_plan.offscreen_target_count(), 0);
    assert_eq!(programmed.metrics.pass_count, filled.metrics.pass_count);
    assert_eq!(programmed.metrics.draw_calls, filled.metrics.draw_calls + 1);
    Ok(())
}

fn animated_frames(
    backend: &mut dyn CanvasBackend<HostTarget>,
) -> Result<Vec<(ExecutionPlan, WorkingImage)>, VulkanTestFailure> {
    let [width, height] = EXTENT;
    let extent = PixelExtent::new(width, height)?;
    let partial = wallpaper()?.rect;
    let mut target = HostTarget::new(extent, PARITY_SPACE);
    let mut planner = FramePlanner::default();
    let frames = ([0.0, 1.3, 2.6].into_iter().enumerate())
        .map(|(frame, phase)| {
            let mut session = FrameSession::default();
            let mut draft = session.begin(extent);
            record_wallpaper(&mut draft, phase)?;
            if frame > 0 {
                draft.set_damage(partial);
            }
            let plan = planner.plan(draft.finish_borrowed())?;
            let drawn = backend.execute_plan(&mut target, &plan, ReadbackRequest::WorkingPixels)?;
            let working = working_of(&drawn)?.clone();
            Ok((plan, working))
        })
        .collect();
    backend.retire(target.key());
    frames
}

#[test]
fn vulkan_redraws_an_animated_coverage_program_inside_its_damage_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let vulkan = with_test_device(|test_device| animated_frames(&mut test_device.backend))?;
    let mut reference =
        ReferenceBackend::with_programs(ReferencePrecision::WorkingRgba16F, registered_programs()?);
    let expected = animated_frames(&mut reference)?;
    let Some((full_repaint, first)) = vulkan.first() else {
        return Err(VulkanTestFailure::MissingPixels(
            ReadbackRequest::WorkingPixels,
        ));
    };
    let writes = WriteCounts::of(full_repaint)?;
    for (frame, ((_plan, drawn), (_expected_plan, stored))) in
        vulkan.iter().zip(&expected).enumerate()
    {
        let excess = working_excess(drawn, stored, &writes);
        assert!(
            excess.ratio <= 1.0,
            "frame {frame}: at {:?} the working target differs from the reference by {} times the bound",
            excess.at,
            excess.ratio
        );
    }
    let inside = (20, 20);
    assert!(
        (vulkan.iter().skip(1)).all(
            |(_plan, later)| later.pixel(inside.0, inside.1) != first.pixel(inside.0, inside.1)
        ),
        "the animated program draws the same pixels in every frame"
    );
    Ok(())
}

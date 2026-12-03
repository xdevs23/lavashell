// SPDX-License-Identifier: GPL-3.0-only
use super::partial_damage_over_backdrops::{Drawn, assert_repainted_like_fresh};
use super::render_target::{WORKING_OUTPUT, held_render_target, read_by_presenter, reference_of};
use super::{
    TestDevice, VulkanTestFailure, draw_planned, parity_of_drawn, rect, rounded, with_test_device,
    working_excess,
};
use lavashell_draw::{
    BlurEdgeMode, CanvasBackend, DestinationBlur, DrawError, ExecutionPlan, FramePlanner,
    FrameSceneRef, FrameSession, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, HostTarget, InterpolationSpace, NonNegativeScalar, OutputColorSpace, Paint,
    PixelExtent, PixelRect, PositiveScalar, ProgramCall, ReadbackRequest, RoundedBox, RoundedRect,
    UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_glass::{Optics, RoundedLens};
use lavashell_draw_reference::WriteCounts;
use std::sync::Arc;

const MINUTES: [u32; 3] = [22, 23, 24];

struct Taskbar {
    extent: PixelExtent,
    sky: Paint,
    pill: RoundedRect,
    lens: ProgramCall<RoundedLens>,
    tile: RoundedRect,
    changed: PixelRect,
}

impl Taskbar {
    fn new() -> Result<Self, VulkanTestFailure> {
        let pill = rounded([340.0, 640.0, 940.0, 708.0], 34.0)?;
        let optics = Optics {
            refraction: NonNegativeScalar::new(12.0)?,
            dispersion: NonNegativeScalar::new(0.7)?,
            rim: NonNegativeScalar::new(0.14)?,
        };
        let blur = DestinationBlur {
            sigma: PositiveScalar::new(16.0)?,
            edge: BlurEdgeMode::Clamp,
        };
        Ok(Self {
            extent: PixelExtent::new(1280, 720)?,
            sky: sky()?,
            pill,
            lens: RoundedLens::call(optics, RoundedBox::of(&pill)?, Some(blur))?,
            tile: rounded([560.0, 648.0, 592.0, 700.0], 8.0)?,
            changed: rect(556.0, 644.0, 684.0, 704.0)?,
        })
    }

    fn scene<'a>(
        &self,
        session: &'a mut FrameSession,
        minute: u32,
        damage: Option<PixelRect>,
    ) -> Result<FrameSceneRef<'a>, VulkanTestFailure> {
        let whole = rounded([0.0, 0.0, 1280.0, 720.0], 0.0)?;
        let digit = clock_digit(minute)?;
        let mut draft = session.begin(self.extent);
        draft.clear(WorkingColor::from_srgb_u8(6, 10, 32, 255));
        if let Some(damage) = damage {
            draft.set_damage(damage);
        }
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(whole, self.sky.clone());
            leaf.fill_rounded_rect(self.tile, tile_paint(minute));
            leaf.run_program(self.pill, self.lens.clone());
            leaf.fill_rounded_rect(
                self.pill,
                Paint::solid(WorkingColor::from_srgb_u8(255, 255, 255, 40)),
            );
            leaf.fill_rounded_rect(
                digit,
                Paint::solid(WorkingColor::from_srgb_u8(240, 244, 255, 255)),
            );
        });
        Ok(draft.finish_borrowed())
    }

    fn plan(
        &self,
        minute: u32,
        damage: Option<PixelRect>,
    ) -> Result<ExecutionPlan, VulkanTestFailure> {
        let mut session = FrameSession::default();
        Ok(FramePlanner::default().plan(self.scene(&mut session, minute, damage)?)?)
    }

    fn damage(&self, at: usize) -> Option<PixelRect> {
        (at > 0).then_some(self.changed)
    }
}

fn tile_paint(minute: u32) -> Paint {
    let [red, green, blue] = match minute % 3 {
        0 => [250, 120, 40],
        1 => [40, 200, 120],
        _ => [120, 80, 250],
    };
    Paint::solid(WorkingColor::from_srgb_u8(red, green, blue, 255))
}

fn clock_digit(minute: u32) -> Result<RoundedRect, DrawError> {
    let left = 604.0 + f64::from(minute % 10) * 6.0;
    rounded([left, 660.0, left + 12.0, 688.0], 2.0)
}

fn sky() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(8, 16, 48, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(24, 60, 140, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(0.0, 720.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

#[test]
fn a_glass_taskbar_over_a_gradient_matches_the_reference_on_fresh_and_partially_damaged_host_frames()
-> Result<(), VulkanTestFailure> {
    let taskbar = Taskbar::new()?;
    let space = OutputColorSpace::SrgbRgba8;
    with_test_device(|TestDevice { backend, .. }| {
        let mut fresh = Vec::new();
        for minute in MINUTES {
            let mut session = FrameSession::default();
            let scene = taskbar.scene(&mut session, minute, None)?;
            let (plan, frame) = draw_planned(backend, scene, space)?;
            parity_of_drawn(scene, &plan, &frame)?
                .assert_within_bounds(&format!("taskbar at minute {minute}"));
            fresh.push(Drawn {
                redrawn: None,
                frame,
            });
        }
        let mut target = HostTarget::new(taskbar.extent, space);
        let repainted = (MINUTES.iter().enumerate())
            .map(|(at, &minute)| {
                let plan = taskbar.plan(minute, taskbar.damage(at))?;
                let frame = backend.execute_plan(
                    &mut target,
                    &plan,
                    ReadbackRequest::WorkingAndOutputPixels,
                )?;
                Ok(Drawn {
                    redrawn: plan.scissor(),
                    frame,
                })
            })
            .collect::<Result<Vec<_>, VulkanTestFailure>>();
        CanvasBackend::<HostTarget>::retire(backend, target.key());
        assert_repainted_like_fresh(&repainted?, &fresh)
    })
}

#[test]
fn a_glass_taskbar_over_a_gradient_matches_the_reference_on_a_render_target_damaged_inside_the_glass()
-> Result<(), VulkanTestFailure> {
    let taskbar = Taskbar::new()?;
    let plans = (MINUTES.iter().enumerate())
        .map(|(at, &minute)| taskbar.plan(minute, taskbar.damage(at)))
        .collect::<Result<Vec<_>, _>>()?;
    let writes = (plans.iter()).try_fold(Vec::<WriteCounts>::new(), |mut so_far, plan| {
        let counts = match so_far.last() {
            Some(earlier) => {
                let mut counts = earlier.clone();
                counts.add_frame(plan)?;
                counts
            }
            None => WriteCounts::of(plan)?,
        };
        so_far.push(counts);
        Ok::<_, DrawError>(so_far)
    })?;
    with_test_device(
        |TestDevice {
             device, backend, ..
         }| {
            let mut target = held_render_target(device, taskbar.extent, WORKING_OUTPUT, [0.0; 4])?;
            for (at, (plan, writes)) in plans.iter().zip(&writes).enumerate() {
                let _presented_frame =
                    backend.execute_plan(&mut target, plan, ReadbackRequest::None)?;
                let drawn = read_by_presenter(&mut target)?;
                let drawn_so_far: Vec<&ExecutionPlan> = plans.iter().take(at + 1).collect();
                let reference = reference_of(&drawn_so_far, taskbar.extent)?;
                let excess = working_excess(&drawn, &reference, writes);
                assert!(
                    excess.ratio <= 1.0,
                    "frame {at}: at {:?} the render target differs from the reference by {} times the bound for the writes that reach the pixel",
                    excess.at,
                    excess.ratio
                );
            }
            Ok(())
        },
    )
}

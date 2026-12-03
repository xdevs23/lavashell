// SPDX-License-Identifier: GPL-3.0-only
use crate::{REFERENCE_BACKEND_NAME, ReferenceBackend, ReferencePrecision, WriteCounts};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlendMode, BlurEdgeMode, CanvasBackend, CompletedFrame,
    CornerRadii, CornerRadius, DrawError, ExecutionPlan, FillRule, FrameDraft, FramePlanner,
    FrameSession, GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, Group,
    HostTarget, HuePath, InterpolationSpace, OutputColorSpace, Paint, PathCommand, PathContour,
    PathData, PixelBuffer, PixelExtent, PixelRect, PositiveScalar, ReadbackPixels, ReadbackRequest,
    RoundedRect, RoundedShadow, ScalarError, ShadowInterior, TimingLabel, UnitInterval,
    UntimedPasses, VectorPoint, WorkingColor, WorkingImage, register_backend, select_backend,
};
use lavashell_store::{ContenderRank, ProbeOutcome, SelectionError, Store};
use std::sync::Arc;

mod backdrops_in_groups;
mod direct_oracle_damage;
mod discarded_scopes;
mod glyph_write_counts;
mod half_float_rounding;
mod hidden_groups;
mod retained_leaves;

#[derive(Debug, thiserror::Error)]
enum ReferenceTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error("the selection did not find a ready backend")]
    Selection(#[from] SelectionError<DrawError>),
    #[error("the frame does not contain the pixels requested with {0:?}")]
    MissingPixels(ReadbackRequest),
    #[error("the plan has no {0}")]
    MissingFromPlan(&'static str),
    #[error("the test has no {0}")]
    MissingFixture(&'static str),
}

fn rect(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<PixelRect, DrawError> {
    PixelRect::from_edges(min_x, min_y, max_x, max_y)
}

fn rounded(edges: [f64; 4], radii: CornerRadii) -> Result<RoundedRect, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    Ok(RoundedRect::new(rect(min_x, min_y, max_x, max_y)?, radii))
}

fn output_of(frame: CompletedFrame) -> Result<PixelBuffer, ReferenceTestFailure> {
    match frame.readback {
        ReadbackPixels::Output(output) | ReadbackPixels::WorkingAndOutput { output, .. } => {
            Ok(output)
        }
        ReadbackPixels::None | ReadbackPixels::Working(_) => Err(
            ReferenceTestFailure::MissingPixels(ReadbackRequest::OutputPixels),
        ),
    }
}

fn root_image(backend: &ReferenceBackend) -> Result<&WorkingImage, ReferenceTestFailure> {
    backend
        .root_image()
        .ok_or(ReferenceTestFailure::MissingPixels(
            ReadbackRequest::WorkingAndOutputPixels,
        ))
}

#[test]
fn select_backend_returns_the_reference_backend_after_unavailable_and_failed_contenders()
-> Result<(), ReferenceTestFailure> {
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    register_backend::<dyn CanvasBackend<HostTarget>>(
        &mut registered,
        "absent-device",
        ContenderRank::Preferred,
        Arc::new(|_registered, _offered| ProbeOutcome::Unavailable),
    );
    register_backend::<dyn CanvasBackend<HostTarget>>(
        &mut registered,
        "broken-device",
        ContenderRank::Standard,
        Arc::new(|_registered, _offered| {
            ProbeOutcome::Failed(DrawError::EmptyExtent {
                width: 0,
                height: 0,
            })
        }),
    );
    let selected = select_backend::<dyn CanvasBackend<HostTarget>>(&registered, &Store::default())?;
    assert_eq!(selected.name, REFERENCE_BACKEND_NAME);
    assert_eq!(
        (selected.passed_over.iter())
            .map(|failure| failure.name)
            .collect::<Vec<_>>(),
        ["broken-device"]
    );
    let mut backend = selected.value;
    assert_eq!(backend.name(), REFERENCE_BACKEND_NAME);

    let extent = PixelExtent::new(32, 32)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(20, 30, 40, 255));
    let card = rounded([4.0, 4.0, 28.0, 28.0], CornerRadii::uniform(6.0)?)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            card,
            Paint::solid(WorkingColor::from_srgb_u8(240, 80, 60, 255)),
        );
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let output =
        output_of(backend.execute_plan(&mut target, &plan, ReadbackRequest::OutputPixels)?)?;
    let center = output.pixel_rgba8(16, 16)?;
    assert!(
        center[..3]
            .iter()
            .zip([240_u8, 80, 60])
            .all(|(drawn, expected)| drawn.abs_diff(expected) <= 1),
        "{center:?}"
    );
    assert_eq!(center[3], 255);
    Ok(())
}

fn record_invariance_scene(draft: &mut FrameDraft<'_>) -> Result<(), DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(250, 90, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    let gradient = Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(8.0, 8.0)?,
            end: VectorPoint::new(56.0, 56.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklch(HuePath::Shorter),
    )?);
    let shadow = RoundedShadow {
        caster: rounded([12.0, 12.0, 52.0, 52.0], CornerRadii::uniform(10.0)?)?,
        sigma: PositiveScalar::new(4.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 140),
        interior: ShadowInterior::Cut,
    };
    let (small, medium) = (CornerRadii::uniform(3.0)?, CornerRadii::uniform(6.0)?);
    let (corner_a, corner_b) = (
        rounded([4.0, 4.0, 14.0, 14.0], small)?,
        rounded([48.0, 48.0, 60.0, 60.0], small)?,
    );
    let (overlap_a, overlap_b) = (
        rounded([16.0, 16.0, 40.0, 40.0], medium)?,
        rounded([24.0, 24.0, 48.0, 48.0], medium)?,
    );
    let (disjoint, overlapping) = (
        Group::with_opacity(UnitInterval::new(0.6)?),
        Group::with_opacity(UnitInterval::new(0.5)?),
    );
    let blurred = Group {
        blur: Some(PositiveScalar::new(2.5)?),
        ..Group::with_opacity(UnitInterval::new(0.9)?)
    };
    let turn = AffineTransform::translation(32.0, 6.0)?.concat(AffineTransform::rotation(0.35)?)?;
    let turned_clip = rounded(
        [-2.0, 0.0, 22.0, 20.0],
        CornerRadii::all(CornerRadius::elliptical(6.0, 3.0)?),
    )?;
    let blur = BackdropBlur {
        region: rounded([20.0, 20.0, 44.0, 44.0], CornerRadii::uniform(8.0)?)?,
        sigma: PositiveScalar::new(3.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 45)),
    };
    let accent =
        Paint::solid(WorkingColor::from_srgb_u8(240, 200, 60, 230)).with_blend(BlendMode::Screen);
    draft.clear(WorkingColor::from_srgb_u8(16, 18, 24, 255));
    draft.draw(|leaf| {
        leaf.rounded_shadow(shadow);
        leaf.grouped(disjoint, |group| {
            group.fill_rounded_rect(
                corner_a,
                Paint::solid(WorkingColor::from_srgb_u8(200, 50, 50, 255)),
            );
            group.fill_rounded_rect(
                corner_b,
                Paint::solid(WorkingColor::from_srgb_u8(50, 200, 90, 255)),
            );
        });
        leaf.grouped(overlapping, |group| {
            group.fill_rounded_rect(overlap_a, Paint::gradient(Arc::clone(&gradient)));
            group.fill_rounded_rect(
                overlap_b,
                Paint::solid(WorkingColor::from_srgb_u8(255, 255, 255, 220)),
            );
        });
        leaf.grouped(blurred, |group| {
            group.fill_rounded_rect(corner_b, accent.clone());
        });
        leaf.transformed(turn, |turned| {
            turned.clipped(turned_clip, |clipped| {
                clipped.fill_rounded_rect(corner_a, accent.clone());
            });
        });
        leaf.backdrop_blur(blur);
    });
    Ok(())
}

#[test]
fn execute_plan_matches_evaluate_direct_oracle_bit_for_bit() -> Result<(), ReferenceTestFailure> {
    let extent = PixelExtent::new(64, 64)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    record_invariance_scene(&mut draft)?;
    let scene = draft.finish_borrowed();
    let readback = ReadbackRequest::WorkingAndOutputPixels;

    let mut oracle = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut direct_target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let direct = oracle.evaluate_direct_oracle(&mut direct_target, scene, readback)?;
    let plan = FramePlanner::default().plan(scene)?;
    assert_eq!(plan.metrics().folded_groups, 1);
    assert_eq!(plan.metrics().offscreen_targets, 1);
    let mut planned_backend = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut planned_target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let planned = planned_backend.execute_plan(&mut planned_target, &plan, readback)?;

    assert_eq!(root_image(&oracle)?, root_image(&planned_backend)?);
    assert_eq!(direct.readback, planned.readback);
    Ok(())
}

fn record_transformed_scene(draft: &mut FrameDraft<'_>, shade: u8) -> Result<(), DrawError> {
    let skew = AffineTransform::new([1.0, 0.12, -0.25, 1.0, 9.0, 2.0])?;
    let turn = AffineTransform::translation(24.0, 4.0)?.concat(AffineTransform::rotation(0.7)?)?;
    let card_radii = CornerRadii::new(
        CornerRadius::elliptical(9.0, 4.0)?,
        CornerRadius::elliptical(3.0, 3.0)?,
        CornerRadius::elliptical(0.0, 0.0)?,
        CornerRadius::elliptical(6.0, 8.0)?,
    );
    let card = rounded([2.0, 4.0, 34.0, 30.0], card_radii)?;
    let clip = rounded([0.0, 0.0, 30.0, 28.0], CornerRadii::uniform(7.0)?)?;
    let ring = (
        rounded([14.0, 14.0, 36.0, 34.0], CornerRadii::uniform(8.0)?)?,
        rounded(
            [18.0, 18.0, 32.0, 30.0],
            CornerRadii::all(CornerRadius::elliptical(4.0, 2.0)?),
        )?,
    );
    let star = Arc::new(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(VectorPoint::new(4.0, 40.0)?),
        PathCommand::LineTo(VectorPoint::new(30.0, 26.0)?),
        PathCommand::QuadTo(VectorPoint::new(40.0, 46.0)?, VectorPoint::new(10.0, 28.0)?),
        PathCommand::LineTo(VectorPoint::new(26.0, 46.0)?),
        PathCommand::Close,
    ])]));
    let group = Group::with_opacity(UnitInterval::new(0.7)?);
    let blurred = Group {
        blur: Some(PositiveScalar::new(2.5)?),
        ..Group::with_opacity(UnitInterval::new(0.85)?)
    };
    let frosted = Group::with_opacity(UnitInterval::new(0.8)?);
    let backdrop = BackdropBlur {
        region: rounded([16.0, 8.0, 44.0, 30.0], CornerRadii::uniform(5.0)?)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Decal,
        tint: Some(WorkingColor::from_srgb_u8(255, 240, 220, 60)),
    };
    let root_backdrop = BackdropBlur {
        region: rounded([6.0, 30.0, 30.0, 50.0], CornerRadii::uniform(4.0)?)?,
        sigma: PositiveScalar::new(1.5)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let fill = Paint::solid(WorkingColor::from_srgb_u8(shade, 180, 140, 255));
    let glaze =
        Paint::solid(WorkingColor::from_srgb_u8(240, 240, 255, 200)).with_blend(BlendMode::Overlay);
    let ink = Paint::solid(WorkingColor::from_srgb_u8(30, 60, shade, 210));
    draft.clear(WorkingColor::from_srgb_u8(30, 35, 45, 255));
    draft.draw(|leaf| {
        leaf.transformed(skew, |skewed| {
            skewed.clipped(clip, |clipped| {
                clipped.transformed(turn, |turned| turned.fill_rounded_rect(card, fill.clone()));
                clipped.fill_band(ring.0, ring.1, glaze.clone());
            });
        });
        leaf.grouped(group, |grouped| {
            grouped.transformed(turn, |turned| {
                turned.fill_path(Arc::clone(&star), FillRule::EvenOdd, ink.clone());
            });
            grouped.fill_rounded_rect(card, ink.clone());
        });
        leaf.grouped(blurred, |grouped| {
            grouped.fill_rounded_rect(ring.1, fill.clone());
        });
        leaf.grouped(frosted, |grouped| {
            grouped.fill_rounded_rect(ring.0, ink.clone());
            grouped.backdrop_blur(backdrop);
            grouped.fill_band(ring.0, ring.1, glaze.clone());
        });
        leaf.backdrop_blur(root_backdrop);
    });
    Ok(())
}

#[test]
fn partial_repaint_matches_full_repaint_inside_fractional_damage_under_blurs_transforms_and_clips()
-> Result<(), ReferenceTestFailure> {
    let extent = PixelExtent::new(56, 56)?;
    let damage = rect(10.3, 12.7, 40.6, 38.2)?;
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let mut frame = |backend: &mut ReferenceBackend,
                     target: &mut HostTarget,
                     shade: u8,
                     damage: Option<PixelRect>| {
        let mut draft = session.begin(extent);
        record_transformed_scene(&mut draft, shade)?;
        if let Some(damage) = damage {
            draft.set_damage(damage);
        }
        let plan = planner.plan(draft.finish_borrowed())?;
        let drawn = backend.execute_plan(target, &plan, ReadbackRequest::OutputPixels)?;
        Ok::<_, ReferenceTestFailure>((plan.scissor(), output_of(drawn)?))
    };
    let mut full_backend = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut full_target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let (_whole_frame, full) = frame(&mut full_backend, &mut full_target, 90, None)?;
    let mut partial_backend = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut partial_target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let (_whole_frame, before) = frame(&mut partial_backend, &mut partial_target, 200, None)?;
    let (redrawn, partial) = frame(&mut partial_backend, &mut partial_target, 90, Some(damage))?;
    let (full_root, partial_root) = (root_image(&full_backend)?, root_image(&partial_backend)?);
    let mut changed = 0_usize;
    for y in 0..extent.height() {
        for x in 0..extent.width() {
            let inside = redrawn.is_some_and(|redrawn| redrawn.overlaps(PixelRect::pixel(x, y)));
            let expected = if inside { &full } else { &before };
            assert_eq!(
                partial.pixel_rgba8(x, y)?,
                expected.pixel_rgba8(x, y)?,
                "({x}, {y}) inside={inside}"
            );
            if inside {
                assert_eq!(
                    partial_root.pixel(x, y),
                    full_root.pixel(x, y),
                    "working pixel ({x}, {y})"
                );
                changed += usize::from(full.pixel_rgba8(x, y)? != before.pixel_rgba8(x, y)?);
            }
        }
    }
    assert!(
        changed > 100,
        "the two frames differ in only {changed} damaged pixels"
    );
    Ok(())
}

fn record_translucent_cards_and_a_far_backdrop(
    draft: &mut FrameDraft<'_>,
) -> Result<(), DrawError> {
    let inside = rounded([14.0, 12.0, 26.0, 18.0], CornerRadii::uniform(2.0)?)?;
    let beside = rounded([30.0, 10.0, 40.0, 20.0], CornerRadii::ZERO)?;
    let far = BackdropBlur {
        region: rounded([46.0, 46.0, 56.0, 56.0], CornerRadii::ZERO)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let translucent = Paint::solid(WorkingColor::from_srgb_u8(240, 40, 40, 128));
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(inside, translucent.clone());
        leaf.fill_rounded_rect(beside, translucent);
        leaf.backdrop_blur(far);
    });
    Ok(())
}

#[test]
fn a_frame_keeps_the_pixels_outside_its_damage_and_repaints_the_pixels_inside_like_a_full_frame()
-> Result<(), ReferenceTestFailure> {
    let extent = PixelExtent::new(56, 56)?;
    let damage = rect(10.0, 8.0, 30.0, 24.0)?;
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(30, 90, 200, 255));
    let held = planner.plan(draft.finish_borrowed())?;
    let mut draft = session.begin(extent);
    record_translucent_cards_and_a_far_backdrop(&mut draft)?;
    let full = planner.plan(draft.finish_borrowed())?;
    let mut draft = session.begin(extent);
    record_translucent_cards_and_a_far_backdrop(&mut draft)?;
    draft.set_damage(damage);
    let partial = planner.plan(draft.finish_borrowed())?;
    let drawn = |plans: &[&ExecutionPlan]| {
        let mut target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
        for plan in plans {
            let mut backend = ReferenceBackend::new(ReferencePrecision::ExactF64);
            let _drawn_frame = backend.execute_plan(&mut target, plan, ReadbackRequest::None)?;
        }
        Ok::<_, DrawError>(target.working().clone())
    };
    let (before, full, partial_image) = (
        drawn(&[&held])?,
        drawn(&[&held, &full])?,
        drawn(&[&held, &partial])?,
    );
    assert_eq!(partial.scissor(), Some(damage));
    for (x, y) in extent.pixels() {
        let inside = damage.overlaps(PixelRect::pixel(x, y));
        let expected = if inside { &full } else { &before };
        assert_eq!(
            partial_image.pixel(x, y),
            expected.pixel(x, y),
            "({x}, {y}) inside={inside}"
        );
    }
    assert_ne!(full.pixel(35, 15), before.pixel(35, 15));
    Ok(())
}

#[test]
fn write_counts_add_one_write_per_op_over_the_clear_of_the_pass() -> Result<(), DrawError> {
    let extent = PixelExtent::new(20, 10)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let paint = Paint::solid(WorkingColor::from_srgb_u8(200, 40, 40, 128));
    let (left, right) = (
        RoundedRect::sharp(rect(0.0, 0.0, 12.0, 10.0)?),
        RoundedRect::sharp(rect(8.0, 0.0, 20.0, 10.0)?),
    );
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(left, paint.clone());
        leaf.fill_rounded_rect(right, paint);
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let counts = WriteCounts::of(&plan)?;
    assert_eq!(
        [counts.at(2, 5), counts.at(10, 5), counts.at(16, 5)],
        [2, 3, 2]
    );
    Ok(())
}

#[test]
fn write_counts_of_a_later_frame_restart_inside_its_damage_and_keep_the_earlier_counts_outside()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(20, 10)?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(200, 40, 40, 128));
    let whole = RoundedRect::sharp(rect(0.0, 0.0, 20.0, 10.0)?);
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let mut frame = |damage: Option<PixelRect>, layers: usize| {
        let mut draft = session.begin(extent);
        if let Some(damage) = damage {
            draft.set_damage(damage);
        }
        draft.draw(|leaf| {
            for _ in 0..layers {
                leaf.fill_rounded_rect(whole, paint.clone());
            }
        });
        planner.plan(draft.finish_borrowed())
    };
    let first = frame(None, 3)?;
    let second = frame(Some(rect(0.0, 0.0, 8.0, 10.0)?), 1)?;
    let mut counts = WriteCounts::of(&first)?;
    counts.add_frame(&second)?;
    assert_eq!([counts.at(2, 5), counts.at(16, 5)], [2, 4]);
    Ok(())
}

#[test]
fn write_counts_refuse_a_later_frame_of_another_extent() -> Result<(), DrawError> {
    let plan_of = |width| {
        let mut session = FrameSession::default();
        let draft = session.begin(PixelExtent::new(width, 10)?);
        FramePlanner::default().plan(draft.finish_borrowed())
    };
    let mut counts = WriteCounts::of(&plan_of(20)?)?;
    assert!(matches!(
        counts.add_frame(&plan_of(24)?),
        Err(DrawError::TargetExtentMismatch { .. })
    ));
    Ok(())
}

#[test]
fn a_frame_asking_for_pass_times_draws_its_pixels_and_returns_the_cpu_as_why_it_has_no_times()
-> Result<(), ReferenceTestFailure> {
    let extent = PixelExtent::new(16, 16)?;
    let card = rounded([2.0, 2.0, 12.0, 12.0], CornerRadii::uniform(3.0)?)?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(200, 80, 60, 255));
    let draw = |timed: bool| {
        let mut session = FrameSession::default();
        let mut draft = session.begin(extent);
        draft.draw(|leaf| {
            if timed {
                leaf.timed(TimingLabel::numbered(1), |timed| {
                    timed.fill_rounded_rect(card, paint.clone());
                });
            } else {
                leaf.fill_rounded_rect(card, paint.clone());
            }
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let mut target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
        ReferenceBackend::new(ReferencePrecision::ExactF64).execute_plan(
            &mut target,
            &plan,
            ReadbackRequest::OutputPixels,
        )
    };
    let (timed, untimed) = (draw(true)?, draw(false)?);
    assert!(matches!(
        timed.timings,
        Err(UntimedPasses::DrawnOnTheCpu {
            backend: REFERENCE_BACKEND_NAME
        })
    ));
    assert_eq!(output_of(timed)?, output_of(untimed)?);
    Ok(())
}

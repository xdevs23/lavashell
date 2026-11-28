// SPDX-License-Identifier: GPL-3.0-only
use super::{
    CompositePass, ExecutionPlan, FramePlanner, PassKind, PlannerMetrics, WorkingTargetId,
};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, CornerRadii, PixelExtent, PixelRect, RoundedRect};
use crate::paint::Paint;
use crate::scalar::{PositiveScalar, UnitInterval};
use crate::scene::{BackdropBlur, FrameSession, Group, LeafDraft};
use crate::shape::RoundedRectShape;

#[derive(Debug, thiserror::Error)]
enum PlanTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the plan holds other passes than the test expects")]
    UnexpectedPasses,
}

fn rect(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<PixelRect, DrawError> {
    PixelRect::from_edges(min_x, min_y, max_x, max_y)
}

fn sharp(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::sharp(rect(min_x, min_y, max_x, max_y)?))
}

fn red() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(200, 40, 40, 255))
}

fn plan_of(
    extent: PixelExtent,
    damage: Option<PixelRect>,
    build: impl FnOnce(&mut LeafDraft),
) -> Result<ExecutionPlan, DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    if let Some(damage) = damage {
        draft.set_damage(damage);
    }
    draft.draw(build);
    FramePlanner::default().plan(draft.finish_borrowed())
}

fn plan_of_group(children: [RoundedRect; 2]) -> Result<ExecutionPlan, DrawError> {
    let half = Group::with_opacity(UnitInterval::new(0.5)?);
    plan_of(PixelExtent::new(100, 100)?, None, |leaf| {
        leaf.grouped(half, |grouped| {
            for child in children {
                grouped.fill_rounded_rect(child, red());
            }
        });
    })
}

fn composites(plan: &ExecutionPlan) -> Vec<CompositePass> {
    (plan.passes().iter())
        .filter_map(|pass| match pass {
            PassKind::CompositeTarget(composite) => Some(composite.clone()),
            PassKind::Geometry(_) | PassKind::BackdropBlur(_) => None,
        })
        .collect()
}

fn only_composite(plan: &ExecutionPlan) -> Result<CompositePass, PlanTestFailure> {
    let [composite] = composites(plan)
        .try_into()
        .map_err(|_others| PlanTestFailure::UnexpectedPasses)?;
    Ok(composite)
}

#[test]
fn planner_folds_disjoint_opacity_groups_and_renders_overlapping_ones_offscreen()
-> Result<(), PlanTestFailure> {
    let disjoint = plan_of_group([sharp(0.0, 0.0, 20.0, 20.0)?, sharp(40.0, 0.0, 60.0, 20.0)?])?;
    assert_eq!(disjoint.metrics().folded_groups, 1);
    assert_eq!(disjoint.metrics().offscreen_targets, 0);
    assert!(
        (disjoint.ops.iter()).all(|op| op.group_opacity().map(UnitInterval::get) == Some(0.5)),
        "folded ops keep the group opacity apart from their paint"
    );

    let sharing_a_pixel =
        plan_of_group([sharp(0.0, 0.0, 20.3, 20.0)?, sharp(20.6, 0.0, 40.0, 20.0)?])?;
    assert_eq!(sharing_a_pixel.metrics().folded_groups, 0);
    assert_eq!(sharing_a_pixel.metrics().offscreen_targets, 1);

    let overlapping = plan_of_group([sharp(0.0, 0.0, 30.0, 30.0)?, sharp(15.0, 0.0, 45.0, 30.0)?])?;
    assert_eq!(overlapping.metrics().folded_groups, 0);
    assert_eq!(overlapping.metrics().offscreen_targets, 1);
    assert!((overlapping.ops.iter()).all(|op| op.group_opacity().is_none()));
    assert_eq!(
        only_composite(&overlapping)?.bounds(),
        rect(0.0, 0.0, 45.0, 30.0)?
    );
    Ok(())
}

#[test]
fn group_composite_is_bounded_by_its_children_and_culled_when_they_miss_the_damage()
-> Result<(), PlanTestFailure> {
    let extent = PixelExtent::new(100, 100)?;
    let sigma = PositiveScalar::new(2.0)?;
    let blurred = Group {
        blur: Some(sigma),
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let card = sharp(40.0, 40.0, 50.0, 50.0)?;
    let clip = sharp(10.0, 10.0, 80.0, 45.0)?;
    let drawn = plan_of(extent, None, |leaf| {
        leaf.clipped(clip, |clipped| {
            clipped.grouped(blurred, |grouped| grouped.fill_rounded_rect(card, red()));
        });
    })?;
    let composite = only_composite(&drawn)?;
    let children_and_reach = card.rect.grown(BlurPyramidPlan::largest_reach(sigma)?)?;
    assert!(composite.clip().is_some());
    assert_eq!(
        Some(composite.bounds()),
        children_and_reach
            .intersect(clip.rect)
            .map(PixelRect::covered_pixels)
    );

    let missed = plan_of(extent, Some(rect(0.0, 80.0, 20.0, 100.0)?), |leaf| {
        leaf.grouped(blurred, |grouped| grouped.fill_rounded_rect(card, red()));
    })?;
    assert_eq!(composites(&missed), []);
    assert_eq!(missed.metrics().culled_count, 1);

    let replacing = Group {
        blend: BlendMode::SrcIn,
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let everywhere = plan_of(extent, Some(rect(0.0, 80.0, 20.0, 100.0)?), |leaf| {
        leaf.grouped(replacing, |grouped| grouped.fill_rounded_rect(card, red()));
    })?;
    assert_eq!(
        only_composite(&everywhere)?.bounds(),
        rect(0.0, 80.0, 20.0, 100.0)?
    );
    Ok(())
}

#[test]
fn damage_that_misses_the_target_plans_nothing_and_fractional_damage_scissors_its_covered_pixels()
-> Result<(), PlanTestFailure> {
    let extent = PixelExtent::new(64, 64)?;
    let card = sharp(0.0, 0.0, 64.0, 64.0)?;
    let missed = plan_of(extent, Some(rect(70.0, 70.0, 90.0, 90.0)?), |leaf| {
        leaf.fill_rounded_rect(card, red());
    })?;
    assert_eq!(missed, ExecutionPlan::empty(extent));
    let fractional = plan_of(extent, Some(rect(10.4, 20.6, 30.2, 70.0)?), |leaf| {
        leaf.fill_rounded_rect(card, red());
    })?;
    assert_eq!(fractional.scissor(), Some(rect(10.0, 20.0, 31.0, 64.0)?));
    let [PassKind::Geometry(pass)] = fractional.passes() else {
        return Err(PlanTestFailure::UnexpectedPasses);
    };
    assert_eq!(pass.scissor(), rect(10.0, 20.0, 31.0, 64.0)?);
    Ok(())
}

#[test]
fn overlapping_instances_share_a_batch_only_where_coverage_folds_into_the_source()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(64, 64)?;
    let cards = [0.0, 10.0, 40.0]
        .map(|offset| sharp(offset, 0.0, offset + 20.0, 20.0))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let color = WorkingColor::from_srgb_u8(90, 160, 220, 200);
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    for mode in BlendMode::ALL {
        let mut draft = session.begin(extent);
        draft.draw(|leaf| {
            for card in &cards {
                leaf.fill_rounded_rect(*card, Paint::solid(color).with_blend(mode));
            }
        });
        let batches = planner.plan(draft.finish_borrowed())?.metrics().batch_count;
        let expected = if mode.coverage_folds_into_source() {
            1
        } else {
            2
        };
        assert_eq!(batches, expected, "{mode:?}");
    }
    Ok(())
}

#[test]
fn clip_stack_keeps_every_clip_that_its_bounds_do_not_draw_exactly() -> Result<(), PlanTestFailure>
{
    let extent = PixelExtent::new(64, 64)?;
    let (outer, inner, card) = (
        sharp(2.0, 2.0, 60.0, 60.0)?,
        sharp(8.0, 8.0, 40.0, 40.0)?,
        sharp(4.0, 4.0, 50.0, 50.0)?,
    );
    let turn = AffineTransform::rotation(0.2)?;
    let plan = plan_of(extent, None, |leaf| {
        leaf.clipped(outer, |clipped| {
            clipped.transformed(turn, |turned| {
                turned.clipped(inner, |inside| {
                    inside.fill_rounded_rect(card, Paint::solid(WorkingColor::TRANSPARENT));
                });
            });
        });
    })?;
    let [PassKind::Geometry(pass)] = plan.passes() else {
        return Err(PlanTestFailure::UnexpectedPasses);
    };
    let [batch] = plan.batches_of(pass) else {
        return Err(PlanTestFailure::UnexpectedPasses);
    };
    let [op] = plan.ops_of(batch) else {
        return Err(PlanTestFailure::UnexpectedPasses);
    };
    let turned_inner = RoundedRectShape::new(inner, turn)?;
    let clip = op.clip().ok_or(PlanTestFailure::UnexpectedPasses)?;
    assert_eq!(plan.shapes().clip_shapes(clip), [turned_inner]);
    assert_eq!(
        Some(clip.bounds()),
        outer.rect.intersect(turned_inner.bounds())
    );
    Ok(())
}

fn record_cards(
    leaf: &mut LeafDraft,
    cards: &[RoundedRect],
    color: WorkingColor,
) -> Result<(), DrawError> {
    let isolated = Group::with_opacity(UnitInterval::new(0.8)?);
    let backdrop = BackdropBlur {
        region: RoundedRect::new(
            rect(100.0, 100.0, 400.0, 300.0)?,
            CornerRadii::uniform(12.0)?,
        ),
        sigma: PositiveScalar::new(6.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 40)),
    };
    let clip = RoundedRect::new(
        rect(20.0, 20.0, 1200.0, 700.0)?,
        CornerRadii::uniform(16.0)?,
    );
    leaf.clipped(clip, |clipped| {
        for pair in cards.chunks(2) {
            clipped.grouped(isolated, |grouped| {
                for card in pair {
                    grouped.fill_rounded_rect(*card, Paint::solid(color));
                }
            });
        }
        clipped.backdrop_blur(backdrop);
    });
    Ok(())
}

#[test]
fn plan_into_reuses_its_buffers_and_matches_the_plan_from_a_fresh_planner()
-> Result<(), PlanTestFailure> {
    let extent = PixelExtent::new(1280, 720)?;
    let background = WorkingColor::from_srgb_u8(20, 24, 30, 255);
    let card_color = WorkingColor::from_srgb_u8(60, 70, 90, 255);
    let radii = CornerRadii::uniform(10.0)?;
    let cards = (0..50_u32)
        .map(|index| {
            let (column, row) = (f64::from(index % 10), f64::from(index / 10));
            Ok(RoundedRect::new(
                PixelRect::from_origin_size(column * 120.0, row * 130.0, 130.0, 110.0)?,
                radii,
            ))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let mut session = FrameSession::default();
    let mut record_and_plan = |planner: &mut FramePlanner, plan: &mut ExecutionPlan| {
        let mut draft = session.begin(extent);
        draft.clear(background);
        let mut recorded = Ok(());
        draft.draw(|leaf| recorded = record_cards(leaf, &cards, card_color));
        recorded?;
        planner.plan_into(draft.finish_borrowed(), plan)
    };
    let mut planner = FramePlanner::default();
    let mut plan = ExecutionPlan::empty(extent);
    record_and_plan(&mut planner, &mut plan)?;
    let buffers = (
        plan.passes.as_ptr(),
        plan.batches.as_ptr(),
        plan.ops.as_ptr(),
    );
    for _frame in 0..8 {
        record_and_plan(&mut planner, &mut plan)?;
    }
    let mut fresh = ExecutionPlan::empty(extent);
    record_and_plan(&mut FramePlanner::default(), &mut fresh)?;

    assert_eq!(
        (
            plan.passes.as_ptr(),
            plan.batches.as_ptr(),
            plan.ops.as_ptr()
        ),
        buffers
    );
    assert_eq!(plan, fresh);
    assert_eq!(plan.scissor(), Some(PixelRect::from_extent(extent)));
    assert_eq!(
        plan.metrics(),
        PlannerMetrics {
            pass_count: 1 + 25 * 2 + 1,
            batch_count: 25,
            primitive_count: 50,
            culled_count: 0,
            folded_groups: 0,
            offscreen_targets: 1,
        }
    );
    let [PassKind::Geometry(first), ..] = plan.passes() else {
        return Err(PlanTestFailure::UnexpectedPasses);
    };
    assert_eq!(
        (first.target(), first.clear()),
        (WorkingTargetId::ROOT, Some(background))
    );
    Ok(())
}

#[test]
fn failed_plan_into_leaves_an_empty_plan() -> Result<(), DrawError> {
    let extent = PixelExtent::new(32, 32)?;
    let card = sharp(2.0, 2.0, 20.0, 20.0)?;
    let huge = AffineTransform::scale(1e200, 1e200)?;
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let mut plan = ExecutionPlan::empty(extent);
    let mut draft = session.begin(extent);
    draft.draw(|leaf| leaf.fill_rounded_rect(card, red()));
    planner.plan_into(draft.finish_borrowed(), &mut plan)?;
    assert_eq!(plan.metrics().primitive_count, 1);

    let mut draft = session.begin(extent);
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(card, red());
        leaf.transformed(huge, |outer| {
            outer.transformed(huge, |inner| inner.fill_rounded_rect(card, red()));
        });
    });
    assert!(
        planner
            .plan_into(draft.finish_borrowed(), &mut plan)
            .is_err()
    );
    assert_eq!(plan, ExecutionPlan::empty(extent));
    Ok(())
}

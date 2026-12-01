// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::effect_registry::register_effect;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_draw::{FrameId, FrameTimings, PassTiming, PassTimings};
use lavashell_effect_quality::{
    BudgetChooser, EffectId, GpuTime, OfferedVariant, VariantId, VariantQuality,
};
use lavashell_store::Store;
use std::time::Duration;

const SURFACE: SurfaceId = SurfaceId::numbered(30);

const EFFECT: EffectId = EffectId(3000);

const REGULAR: Duration = Duration::from_millis(4);

const LIVE: DrawId = DrawId {
    surface: SURFACE,
    leaf: SceneTree::LEAF,
    ordinal: 0,
    effect: EFFECT,
};

fn key(draw: DrawId) -> DrawTimeKey {
    DrawTimeKey {
        draw,
        variant: VariantId(1),
    }
}

fn budget(gpu_time: Duration) -> FrameBudget {
    FrameBudget {
        surface: SURFACE,
        gpu_time: Some(gpu_time),
    }
}

fn circle() -> [DrawCommand; 1] {
    [DrawCommand::Circle {
        center: Point::new(10.dp(), 10.dp()),
        radius: 4.dp(),
        brush: Color::WHITE.into(),
    }]
}

struct Variants(&'static [u64]);

const ONE_VARIANT: Variants = Variants(&[1]);

impl crate::effect_registry::Effect for Variants {
    fn variants(
        &self,
        _: &DrawCommand,
        _: DrawTarget,
        _: &lavashell_draw::ProgramLayer,
    ) -> Vec<OfferedVariant> {
        (self.0.iter().zip(0..))
            .map(|(variant, quality)| OfferedVariant {
                variant: VariantId(*variant),
                quality: VariantQuality(quality),
            })
            .collect()
    }

    fn record(
        &self,
        _: &DrawCommand,
        _: VariantId,
        _: &crate::bridge::Recording<'_>,
        _: &mut lavashell_draw::LeafDraft,
    ) -> Result<(), crate::bridge::BridgeError> {
        Ok(())
    }
}

fn planned_painter(tree: &SceneTree) -> Result<Painter, TestError> {
    planned_painter_offering(tree, ONE_VARIANT)
}

fn planned_painter_offering(tree: &SceneTree, offered: Variants) -> Result<Painter, TestError> {
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    register_effect(
        &mut registered,
        EFFECT,
        |command| matches!(command, DrawCommand::Circle { .. }),
        offered,
    );
    let mut painter = Painter::new(
        &registered,
        &crate::test_font::no_system_fonts(),
        crate::test_surfaces::grayscale_text(),
    )?;
    painter.effect_quality(BudgetChooser::default());
    painter.time_passes_on(Ok(()));
    plan(&mut painter, tree, budget(Duration::from_millis(16)))?;
    Ok(painter)
}

fn plan(painter: &mut Painter, tree: &SceneTree, budget: FrameBudget) -> Result<(), TestError> {
    let at = tree.at(Duration::ZERO);
    let quality = painter.plan_scene_effects(at, budget, Affine::IDENTITY)?;
    assert_eq!(quality, QualityChange::Unchanged);
    Ok(())
}

fn gpu_time(painter: &Painter, draw: DrawId) -> GpuTime {
    (painter.effect_planner.draw_times).gpu_time(key(draw))
}

fn timed(painter: &Painter) -> bool {
    painter.effect_planner.surfaces[&SURFACE].timed
}

#[test]
fn draw_times_follow_the_live_draws_and_surfaces() -> Result<(), TestError> {
    let tree = SceneTree::with_leaf(circle())?;
    let mut painter = planned_painter(&tree)?;
    let stale = DrawId { ordinal: 1, ..LIVE };
    for draw in [LIVE, LIVE, stale, stale] {
        (painter.effect_planner).record_effect_time(TimedEffect::Chosen(key(draw)), REGULAR);
    }
    plan(&mut painter, &tree, budget(Duration::from_millis(16)))?;
    assert_eq!(gpu_time(&painter, LIVE).expected(), Some(REGULAR));
    assert_eq!(gpu_time(&painter, stale), GpuTime::default());
    painter.forget_surface(SURFACE);
    (painter.effect_planner).record_effect_time(TimedEffect::Chosen(key(LIVE)), REGULAR);
    assert_eq!(gpu_time(&painter, LIVE), GpuTime::default());
    Ok(())
}

#[test]
fn frames_are_timed_until_samples_recur_and_then_while_the_plan_leaves_gpu_time()
-> Result<(), TestError> {
    let tree = SceneTree::with_leaf(circle())?;
    let mut painter = planned_painter(&tree)?;
    assert!(timed(&painter));
    for _ in 0..2 {
        (painter.effect_planner).record_effect_time(TimedEffect::Chosen(key(LIVE)), REGULAR);
    }
    plan(&mut painter, &tree, budget(REGULAR * 2))?;
    assert!(timed(&painter));
    let at = tree.at(Duration::ZERO);
    let untimed = painter.plan_scene_effects(at, budget(REGULAR), Affine::IDENTITY)?;
    assert!(!timed(&painter));
    assert_eq!(untimed, QualityChange::Changed);
    Ok(())
}

#[test]
fn a_first_measurement_arrives_for_the_variant_it_was_submitted_for() -> Result<(), TestError> {
    let tree = SceneTree::with_leaf(circle())?;
    let mut painter = planned_painter(&tree)?;
    (painter.effect_planner.draw_times).await_first_measurement(key(LIVE));
    (painter.effect_planner).record_effect_time(TimedEffect::FirstDraw(key(LIVE)), REGULAR);
    assert_eq!(gpu_time(&painter, LIVE).estimate, Some(REGULAR));
    assert_eq!(gpu_time(&painter, LIVE).drawn.samples(), 0);
    Ok(())
}

fn chosen_and_first_drawn(
    painter: &Painter,
) -> Result<(VariantId, Vec<(VariantId, TimingLabel)>), TestError> {
    let planned = (painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    let Some(Choice::Draw(chosen)) = planned.choices.get(&LIVE).copied() else {
        return Err(TestError::Unexpected("a drawn variant of the live draw"));
    };
    let first_drawn = planned.first_draws.get(&LIVE).cloned().unwrap_or_default();
    Ok((chosen, first_drawn))
}

#[test]
fn a_variant_not_drawn_yet_is_labelled_for_a_first_draw_and_learns_its_time_from_that_frame()
-> Result<(), TestError> {
    let tree = SceneTree::with_leaf(circle())?;
    let mut painter = planned_painter_offering(&tree, Variants(&[1, 2]))?;
    let (chosen, first_drawn) = chosen_and_first_drawn(&painter)?;
    let [(unseen, label)] = first_drawn[..] else {
        return Err(TestError::Unexpected(
            "one variant labelled for a first draw",
        ));
    };
    assert_ne!(unseen, chosen);
    let frame = FrameId::numbered(0);
    painter.record_gpu_timings(
        SURFACE,
        &Ok(PassTimings {
            drawn: frame,
            finished: vec![FrameTimings {
                frame,
                passes: vec![PassTiming {
                    label,
                    elapsed: REGULAR,
                }],
            }],
        }),
    );
    let measured = DrawTimeKey {
        draw: LIVE,
        variant: unseen,
    };
    let estimate = (painter.effect_planner.draw_times)
        .gpu_time(measured)
        .estimate;
    assert_eq!(estimate, Some(REGULAR));
    let replanned = painter.plan_scene_effects(
        tree.at(Duration::ZERO),
        budget(Duration::from_millis(16)),
        Affine::IDENTITY,
    )?;
    assert_eq!(replanned, QualityChange::Changed);
    let (_chosen, first_drawn) = chosen_and_first_drawn(&painter)?;
    assert!(
        first_drawn.iter().all(|(variant, _)| *variant != unseen),
        "{first_drawn:?}"
    );
    Ok(())
}

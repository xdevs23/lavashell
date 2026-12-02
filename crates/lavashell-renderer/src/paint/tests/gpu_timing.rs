// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::FrameTiming;
use crate::bridge::{BridgeError, Recording};
use crate::effect_registry::QualityChange;
use crate::effect_registry::{DrawTarget, Effect, register_effect};
use crate::failure::DrawFailure;
use lavashell_core::frame::GpuFrameTime;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, CornerRadii, DrawError, FrameId, FrameTimings, LeafDraft, Paint,
    PassKind, PassTiming, PassTimings, PixelRect, PositiveScalar, RoundedRect, ScalarError,
    TimingLabel, UntimedPasses, WorkingColor,
};
use lavashell_effect_quality::{
    BudgetChooser, Choice, EffectId, FrameBudget, OfferedVariant, VariantId, VariantQuality,
};
use std::collections::BTreeSet;

#[test]
fn a_frame_measured_on_the_gpu_labels_every_pass_and_its_time_comes_back_for_its_surface()
-> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    screen.painter.time_gpu_frames(FrameTiming::Measured);
    screen.painter.time_passes_on(Ok(()));
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    let labels: Vec<_> = (screen.plan.passes().iter())
        .map(|pass| pass.timing_labels().to_vec())
        .collect();
    let Some([label]) = labels.first().map(Vec::as_slice) else {
        return Err(TestError::Unexpected("one label on the first pass"));
    };
    assert!(
        labels.iter().all(|labels| labels == &[*label]),
        "{labels:?}"
    );
    let elapsed = Duration::from_micros(40);
    let timing = PassTiming {
        label: *label,
        elapsed,
    };
    let frame = FrameId::numbered(0);
    screen.painter.record_gpu_timings(
        SURFACE,
        &Ok(PassTimings {
            drawn: frame,
            finished: vec![FrameTimings {
                frame,
                passes: vec![timing],
            }],
        }),
    );
    let measured = GpuFrameTime {
        sequence: 1,
        elapsed,
    };
    assert_eq!(screen.painter.take_gpu_frame_time(SURFACE), Some(measured));
    Ok(())
}

#[test]
fn a_frame_not_measured_on_the_gpu_carries_no_label() -> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    assert!(
        (screen.plan.passes().iter()).all(|pass| pass.timing_labels().is_empty()),
        "{:?}",
        screen.plan.passes()
    );
    Ok(())
}

#[test]
fn a_frame_measured_on_a_backend_that_cannot_time_passes_carries_no_label() -> Result<(), TestError>
{
    let mut screen = Screen::unscaled()?;
    screen.painter.time_gpu_frames(FrameTiming::Measured);
    let untimed = UntimedPasses::DrawnOnTheCpu { backend: "cpu" };
    screen.painter.time_passes_on(Err(untimed));
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    assert!(
        (screen.plan.passes().iter()).all(|pass| pass.timing_labels().is_empty()),
        "{:?}",
        screen.plan.passes()
    );
    Ok(())
}

const VARIANT_COLORS: [(VariantId, [u8; 3]); 2] =
    [(VariantId(1), [255, 40, 0]), (VariantId(2), [0, 90, 255])];

fn color_of(variant: VariantId) -> Option<WorkingColor> {
    (VARIANT_COLORS.iter())
        .find(|(of, _)| *of == variant)
        .map(|(_, [red, green, blue])| WorkingColor::from_srgb_u8(*red, *green, *blue, 255))
}

struct ColoredCard {
    card: RoundedRect,
    variants: &'static [(VariantId, [u8; 3])],
}

impl Effect for ColoredCard {
    fn variants(&self, _: &DrawCommand, _: DrawTarget, _: &ProgramLayer) -> Vec<OfferedVariant> {
        (self.variants.iter().zip(0..))
            .map(|((variant, _), quality)| OfferedVariant {
                variant: *variant,
                quality: VariantQuality(quality),
            })
            .collect()
    }

    fn record(
        &self,
        _: &DrawCommand,
        variant: VariantId,
        _: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let color = color_of(variant).ok_or(DrawError::Scalar(ScalarError::NotFinite(f64::NAN)))?;
        leaf.fill_rounded_rect(self.card, Paint::solid(color));
        Ok(())
    }
}

const BUDGET: FrameBudget = FrameBudget {
    surface: SURFACE,
    gpu_time: Some(Duration::from_millis(16)),
};

fn card() -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::new(
        PixelRect::from_edges(4.0, 4.0, 20.0, 16.0)?,
        CornerRadii::uniform(0.0)?,
    ))
}

fn screen_with_colored_card(
    variants: &'static [(VariantId, [u8; 3])],
) -> Result<(Screen, SceneTree), TestError> {
    screen_with_circle_effect(ColoredCard {
        card: card()?,
        variants,
    })
}

fn screen_with_circle_effect(
    effect: impl Effect + 'static,
) -> Result<(Screen, SceneTree), TestError> {
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        let circles = |command: &DrawCommand| matches!(command, DrawCommand::Circle { .. });
        register_effect(registered, EffectId(4100), circles, effect);
        Ok(())
    })?;
    screen.painter.effect_quality(BudgetChooser::default());
    screen.painter.time_passes_on(Ok(()));
    let circle = DrawCommand::Circle {
        center: Point::new(10.dp(), 10.dp()),
        radius: 4.dp(),
        brush: Color::WHITE.into(),
    };
    let scene = tree([leaf(1, None, vec![circle])?])?;
    Ok((screen, scene))
}

fn plan_effects(screen: &mut Screen, scene: &SceneTree) -> Result<QualityChange, Error> {
    (screen.painter).plan_scene_effects(scene.at(Duration::ZERO), BUDGET, Affine::IDENTITY)
}

fn labels_drawn(screen: &Screen) -> BTreeSet<TimingLabel> {
    (screen.plan.passes().iter())
        .flat_map(|pass| pass.timing_labels().iter().copied())
        .collect()
}

#[test]
fn a_retained_effect_leaf_carries_the_label_its_draw_got_after_timing_stopped_and_resumed()
-> Result<(), TestError> {
    let (mut screen, scene) = screen_with_colored_card(&VARIANT_COLORS[..1])?;
    let _first_plan_changes_no_earlier_choice = plan_effects(&mut screen, &scene)?;
    screen.paint_all(&scene)?;
    screen
        .painter
        .time_passes_on(Err(UntimedPasses::DrawnOnTheCpu { backend: "cpu" }));
    let _labels_left_with_the_timing = plan_effects(&mut screen, &scene)?;
    screen.paint_all(&scene)?;
    assert_eq!(labels_drawn(&screen), BTreeSet::new());
    screen.painter.time_passes_on(Ok(()));
    let _labels_back_with_the_timing = plan_effects(&mut screen, &scene)?;
    screen.paint_all(&scene)?;
    let planned = (screen.painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    let labelled: BTreeSet<TimingLabel> = planned.labels.values().copied().collect();
    assert_ne!(labelled, BTreeSet::new());
    assert_eq!(labels_drawn(&screen), labelled);
    Ok(())
}

const UNDRAWABLE: (VariantId, [u8; 3]) = (VariantId(3), [0, 0, 0]);

const UNDRAWABLE_THEN_RED: [(VariantId, [u8; 3]); 2] = [UNDRAWABLE, VARIANT_COLORS[0]];

#[test]
fn a_first_draw_that_fails_leaves_the_chosen_draw_and_is_not_tried_again() -> Result<(), TestError>
{
    let (mut screen, scene) = screen_with_colored_card(&UNDRAWABLE_THEN_RED)?;
    let _first_plan_changes_no_earlier_choice = plan_effects(&mut screen, &scene)?;
    let planned = (screen.painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    let Some((&draw, &Choice::Draw(chosen))) = planned.choices.first_key_value() else {
        return Err(TestError::Unexpected("a drawn variant of the circle"));
    };
    assert_eq!(chosen, VARIANT_COLORS[0].0);
    screen.paint_all(&scene)?;
    let red = color_of(chosen).ok_or(TestError::Unexpected("a colored variant"))?;
    assert_near(screen.pixel(10, 10), red.to_premultiplied());
    assert_eq!(screen.painter.failures.count(DrawFailure::NumberRange), 0);
    assert_eq!(plan_effects(&mut screen, &scene)?, QualityChange::Changed);
    let replanned = (screen.painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    assert_eq!(replanned.first_draws.get(&draw), None);
    Ok(())
}

#[test]
fn a_variant_not_drawn_yet_draws_under_its_label_without_changing_a_pixel() -> Result<(), TestError>
{
    let (mut screen, scene) = screen_with_colored_card(&VARIANT_COLORS)?;
    let _first_plan_changes_no_earlier_choice = plan_effects(&mut screen, &scene)?;
    let planned = (screen.painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    let Some((draw, Choice::Draw(chosen))) = planned.choices.first_key_value() else {
        return Err(TestError::Unexpected("a drawn variant of the circle"));
    };
    let chosen_color = color_of(*chosen).ok_or(TestError::Unexpected("a colored variant"))?;
    let unseen: Vec<TimingLabel> = (planned.first_draws.get(draw).into_iter().flatten())
        .map(|(_, label)| *label)
        .collect();
    screen.paint_all(&scene)?;
    let drawn_labels = labels_drawn(&screen);
    assert_ne!(unseen, []);
    assert!(
        unseen.iter().all(|label| drawn_labels.contains(label)),
        "{unseen:?} among {drawn_labels:?}"
    );
    assert_near(screen.pixel(10, 10), chosen_color.to_premultiplied());
    Ok(())
}

struct FrostedCard {
    card: RoundedRect,
}

const FROST_SIGMAS: [(VariantId, f64); 2] = [(VariantId(1), 1.5), (VariantId(2), 4.0)];

impl Effect for FrostedCard {
    fn variants(&self, _: &DrawCommand, _: DrawTarget, _: &ProgramLayer) -> Vec<OfferedVariant> {
        (FROST_SIGMAS.iter().zip(0..))
            .map(|((variant, _), quality)| OfferedVariant {
                variant: *variant,
                quality: VariantQuality(quality),
            })
            .collect()
    }

    fn record(
        &self,
        _: &DrawCommand,
        variant: VariantId,
        _: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let sigma = (FROST_SIGMAS.iter())
            .find(|(of, _)| *of == variant)
            .map(|(_, sigma)| *sigma)
            .ok_or(DrawError::Scalar(ScalarError::NotFinite(f64::NAN)))?;
        leaf.backdrop_blur(BackdropBlur {
            region: self.card,
            sigma: PositiveScalar::new(sigma)?,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        Ok(())
    }
}

#[test]
fn a_variant_not_drawn_yet_is_timed_only_over_the_passes_it_takes_on_the_target()
-> Result<(), TestError> {
    let (mut screen, scene) = screen_with_circle_effect(FrostedCard { card: card()? })?;
    let _first_plan_changes_no_earlier_choice = plan_effects(&mut screen, &scene)?;
    let planned = (screen.painter.effect_planner.planned(SURFACE))
        .ok_or(TestError::Unexpected("planned effects of the surface"))?;
    let Some((draw, Choice::Draw(_chosen_variant_is_told_apart_by_its_label))) =
        planned.choices.first_key_value()
    else {
        return Err(TestError::Unexpected("a drawn variant of the circle"));
    };
    let chosen = (planned.labels.get(draw).copied())
        .ok_or(TestError::Unexpected("a label on the chosen variant"))?;
    let unseen: Vec<TimingLabel> = (planned.first_draws.get(draw).into_iter().flatten())
        .map(|(_, label)| *label)
        .collect();
    screen.paint_all(&scene)?;
    let passes_under = |label: TimingLabel| -> Vec<&'static str> {
        (screen.plan.passes().iter())
            .filter(|pass| pass.timing_labels().contains(&label))
            .map(|pass| match pass {
                PassKind::Geometry(geometry) if geometry.start().is_some() => "starts a target",
                PassKind::Geometry(_) => "draws geometry",
                PassKind::BackdropBlur(_) => "blurs a backdrop",
                PassKind::CompositeTarget(_) => "composites a target",
            })
            .collect()
    };
    assert_ne!(unseen, []);
    for label in unseen {
        assert_eq!(passes_under(label), passes_under(chosen), "{label:?}");
    }
    assert_eq!(passes_under(chosen), ["blurs a backdrop"]);
    Ok(())
}

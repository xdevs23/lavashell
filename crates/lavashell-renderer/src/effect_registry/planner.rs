// SPDX-License-Identifier: GPL-3.0-only
use super::DrawTarget;
use crate::gpu_timing::TimedEffect;
use crate::{Error, Painter};
use lavashell_core::scene::tree::{NodeKey, Presented};
use lavashell_core::scene::{Affine, DrawCommand};
use lavashell_core::surface::{PerSurface, SurfaceId};
use lavashell_draw::TimingLabel;
use lavashell_effect_quality::{
    Choice, DrawId, DrawTimeKey, DrawTimes, EffectDraw, FrameBudget, QualityChooser, VariantId,
    VariantOption,
};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QualityChange {
    Unchanged,
    Changed,
}

#[derive(Default, PartialEq, Eq)]
pub(crate) struct PlannedEffects {
    pub(crate) choices: BTreeMap<DrawId, Choice>,
    pub(crate) labels: BTreeMap<DrawId, TimingLabel>,
    pub(crate) first_draws: BTreeMap<DrawId, Vec<(VariantId, TimingLabel)>>,
}

#[derive(Default)]
struct SurfaceState {
    effects: PlannedEffects,
    frames_waited: BTreeMap<DrawId, u64>,
    planned: bool,
    timed: bool,
}

#[derive(Clone, Copy)]
struct PlannedFrame {
    budget: FrameBudget,
    dp_to_output: Affine,
}

#[derive(Default)]
pub(crate) struct EffectPlanner {
    chooser: Option<Box<dyn QualityChooser>>,
    draw_times: DrawTimes,
    surfaces: BTreeMap<SurfaceId, SurfaceState>,
}

impl EffectPlanner {
    pub(crate) fn record_effect_time(&mut self, effect: TimedEffect, elapsed: Duration) {
        if !self.surfaces.contains_key(&effect.key().draw.surface) {
            return;
        }
        match effect {
            TimedEffect::Chosen(key) => self.draw_times.record(key, elapsed),
            TimedEffect::FirstDraw(key) => self.draw_times.record_first_measurement(key, elapsed),
        }
    }
}

impl EffectPlanner {
    pub(crate) fn mark_unmeasurable(&mut self, keys: impl IntoIterator<Item = DrawTimeKey>) {
        for key in keys {
            self.draw_times.mark_unmeasurable(key);
        }
    }
}

impl PerSurface for EffectPlanner {
    fn forget_surface(&mut self, surface: SurfaceId) {
        (self.surfaces).retain(|kept, _| *kept != surface);
        self.draw_times.forget_surface(surface);
        if let Some(chooser) = &mut self.chooser {
            chooser.forget_surface(surface);
        }
    }
}

struct Planning {
    frame: PlannedFrame,
    draws: Vec<EffectDraw>,
}

impl Planning {
    const fn new(frame: PlannedFrame) -> Self {
        Self {
            frame,
            draws: Vec::new(),
        }
    }
}

impl EffectPlanner {
    #[must_use]
    pub(crate) fn planned(&self, surface: SurfaceId) -> Option<&PlannedEffects> {
        (self.chooser.as_ref())
            .and(self.surfaces.get(&surface))
            .map(|state| &state.effects)
    }
}

impl Painter {
    pub fn effect_quality(&mut self, chooser: impl QualityChooser + 'static) {
        self.effect_planner.chooser = Some(Box::new(chooser));
    }

    #[must_use]
    pub fn uses_quality_chooser(&self) -> bool {
        self.effect_planner.chooser.is_some()
    }

    pub fn plan_scene_effects(
        &mut self,
        tree: Presented<'_>,
        budget: FrameBudget,
        dp_to_output: Affine,
    ) -> Result<QualityChange, Error> {
        if self.effect_planner.chooser.is_none() {
            (self.effect_planner.surfaces).retain(|kept, _| *kept != budget.surface);
            return Ok(QualityChange::Unchanged);
        }
        let planned = PlannedFrame {
            budget,
            dp_to_output,
        };
        self.choose_effects(tree, Planning::new(planned))
    }

    fn choose_effects(
        &mut self,
        tree: Presented<'_>,
        mut planning: Planning,
    ) -> Result<QualityChange, Error> {
        for leaf in tree.paint_order().leaves() {
            let pixels_per_dp = planning.frame.dp_to_output.then(leaf.world).stretch();
            self.collect_effects(
                leaf.packet.commands(),
                leaf.key,
                pixels_per_dp,
                &mut planning,
            );
        }
        let (budget, draws) = (planning.frame.budget, planning.draws);
        let Some(chooser) = self.effect_planner.chooser.as_mut() else {
            return Ok(QualityChange::Unchanged);
        };
        let plan = chooser.choose(budget, &draws);
        let state = (self.effect_planner.surfaces)
            .entry(budget.surface)
            .or_default();
        let choices = plan.choices();
        for (id, choice) in &choices {
            let frames_waited = state.frames_waited.entry(*id).or_default();
            *frames_waited = if *choice == Choice::Wait {
                frames_waited.saturating_add(1)
            } else {
                0
            };
        }
        (state.frames_waited).retain(|id, _| choices.contains_key(id));
        state.timed = (plan.settled_time())
            .is_none_or(|time| budget.gpu_time.is_none_or(|gpu_time| time < gpu_time));
        let draw_times = &mut self.effect_planner.draw_times;
        draw_times.retain_chosen(budget.surface, &plan);
        let chosen: Vec<DrawTimeKey> = (choices.iter())
            .filter(|_| state.timed)
            .filter_map(|(draw, choice)| match choice {
                Choice::Draw(variant) => Some(DrawTimeKey {
                    draw: *draw,
                    variant: *variant,
                }),
                Choice::Wait => None,
            })
            .collect();
        let first_draws = if state.timed {
            unmeasured_variants(&draws, &choices, draw_times)
        } else {
            Vec::new()
        };
        for key in &first_draws {
            draw_times.await_first_measurement(*key);
        }
        let timed = (chosen.into_iter().map(TimedEffect::Chosen))
            .chain(first_draws.into_iter().map(TimedEffect::FirstDraw));
        let mut planned = PlannedEffects {
            choices,
            ..PlannedEffects::default()
        };
        let labelled = (self.gpu_timing.label_effects(budget.surface, timed))
            .map_err(Error::NumberTimingLabel)?;
        for (effect, label) in labelled {
            match effect {
                TimedEffect::Chosen(key) => {
                    let _one_choice_per_draw = planned.labels.insert(key.draw, label);
                }
                TimedEffect::FirstDraw(key) => {
                    let first_draws = planned.first_draws.entry(key.draw).or_default();
                    first_draws.push((key.variant, label));
                }
            }
        }
        let changed = state.planned && state.effects != planned;
        state.effects = planned;
        state.planned = true;
        if !changed {
            return Ok(QualityChange::Unchanged);
        }
        self.packet_cache.forget_surface(budget.surface);
        Ok(QualityChange::Changed)
    }

    fn collect_effects(
        &mut self,
        commands: &[DrawCommand],
        leaf: NodeKey,
        pixels_per_dp: f64,
        planning: &mut Planning,
    ) {
        let surface = planning.frame.budget.surface;
        let target = DrawTarget { pixels_per_dp };
        let mut ordinal = 0;
        for command in commands {
            if let Some(effect) = self.effect_registry.identify(command) {
                let id = DrawId {
                    surface,
                    leaf,
                    ordinal,
                    effect,
                };
                ordinal += 1;
                let draw_times = &self.effect_planner.draw_times;
                let options = (self
                    .effect_registry
                    .variants(effect, command, target)
                    .into_iter())
                .map(|offered| VariantOption {
                    offered,
                    gpu_time: draw_times.gpu_time(DrawTimeKey {
                        draw: id,
                        variant: offered.variant,
                    }),
                })
                .collect();
                planning.draws.push(EffectDraw {
                    id,
                    frames_waited: (self.effect_planner.surfaces.get(&surface))
                        .and_then(|state| state.frames_waited.get(&id))
                        .copied()
                        .unwrap_or(0),
                    options,
                });
            }
        }
    }
}

fn unmeasured_variants(
    draws: &[EffectDraw],
    choices: &BTreeMap<DrawId, Choice>,
    draw_times: &DrawTimes,
) -> Vec<DrawTimeKey> {
    (draws.iter())
        .filter_map(|draw| match choices.get(&draw.id) {
            Some(Choice::Draw(chosen)) => Some((draw, *chosen)),
            Some(Choice::Wait) | None => None,
        })
        .flat_map(|(draw, chosen)| {
            (draw.options.iter())
                .map(|option| option.offered.variant)
                .filter(move |variant| *variant != chosen)
                .map(move |variant| DrawTimeKey {
                    draw: draw.id,
                    variant,
                })
        })
        .filter(|key| draw_times.lacks_first_measurement(*key))
        .collect()
}

#[cfg(test)]
mod draw_time_tests;

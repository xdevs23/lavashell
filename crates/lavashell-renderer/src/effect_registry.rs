// SPDX-License-Identifier: GPL-3.0-only

mod backdrop;
pub(crate) mod planner;
#[cfg(test)]
mod tests;

pub use planner::QualityChange;
pub(crate) use planner::{EffectPlanner, PlannedEffects};

use crate::bridge::{BridgeError, Recording};
use lavashell_core::scene::DrawCommand;
use lavashell_core::scene::tree::NodeKey;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{LeafDraft, ProgramLayer, TimingLabel};
use lavashell_effect_quality::{Choice, DrawId, DrawTimeKey, EffectId, OfferedVariant, VariantId};
use lavashell_store::Store;
use std::cell::{Cell, RefCell};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) use backdrop::register as register_backdrop;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawTarget {
    pub pixels_per_dp: f64,
}

pub(crate) trait Effect: Send + Sync {
    fn variants(
        &self,
        command: &DrawCommand,
        target: DrawTarget,
        programs: &ProgramLayer,
    ) -> Vec<OfferedVariant>;

    fn record(
        &self,
        command: &DrawCommand,
        variant: VariantId,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError>;
}

type Matcher = fn(&DrawCommand) -> bool;

#[derive(Clone)]
struct Definition {
    accepts: Matcher,
    effect: Arc<dyn Effect>,
}

#[derive(Clone, Default)]
pub(crate) struct EffectRegistry {
    definitions: BTreeMap<EffectId, Definition>,
    registered_twice: BTreeSet<EffectId>,
    programs: ProgramLayer,
}

pub(crate) fn register_effect(
    registered: &mut Store,
    id: EffectId,
    accepts: Matcher,
    effect: impl Effect + 'static,
) {
    registered.layer(|registry: &mut EffectRegistry| {
        if registry.register_effect(id, accepts, effect).is_err() {
            let _first_time_registered_twice = registry.registered_twice.insert(id);
        }
    });
}

impl EffectRegistry {
    pub fn registered_in(registered: &Store) -> Result<Self, crate::Error> {
        let registry = Self {
            programs: registered
                .get::<ProgramLayer>()
                .cloned()
                .unwrap_or_default(),
            ..registered.get::<Self>().cloned().unwrap_or_default()
        };
        if let Some(&id) = registry.registered_twice.first() {
            return Err(crate::Error::DuplicateEffect(id));
        }
        if !registry.definitions.contains_key(&backdrop::ID) {
            return Err(crate::Error::UnregisteredEffect(backdrop::ID));
        }
        Ok(registry)
    }

    pub fn register_effect(
        &mut self,
        id: EffectId,
        accepts: Matcher,
        effect: impl Effect + 'static,
    ) -> Result<(), crate::Error> {
        let Entry::Vacant(slot) = self.definitions.entry(id) else {
            return Err(crate::Error::DuplicateEffect(id));
        };
        let _registered_definition_is_not_needed = slot.insert(Definition {
            accepts,
            effect: Arc::new(effect),
        });
        Ok(())
    }

    pub fn identify(&self, command: &DrawCommand) -> Option<EffectId> {
        self.definition_of(command).map(|(id, _)| id)
    }

    fn definition_of(&self, command: &DrawCommand) -> Option<(EffectId, &Definition)> {
        if command.is_structural() {
            return None;
        }
        self.definitions
            .iter()
            .find(|(_, definition)| (definition.accepts)(command))
            .map(|(id, definition)| (*id, definition))
    }

    pub fn variants(
        &self,
        id: EffectId,
        command: &DrawCommand,
        target: DrawTarget,
    ) -> Vec<OfferedVariant> {
        (self.definitions.get(&id))
            .map(|definition| definition.effect.variants(command, target, &self.programs))
            .unwrap_or_default()
    }
}

pub(crate) struct LeafEffects<'r> {
    pub registry: &'r EffectRegistry,
    pub planned: Option<&'r PlannedEffects>,
    pub unmeasurable: &'r RefCell<Vec<DrawTimeKey>>,
    pub surface: SurfaceId,
    pub leaf: NodeKey,
    pub ordinal: Cell<u64>,
}

impl LeafEffects<'_> {
    pub fn record(
        &self,
        command: &DrawCommand,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Option<Result<(), BridgeError>> {
        let (effect, definition) = self.registry.definition_of(command)?;
        let id = DrawId {
            surface: self.surface,
            leaf: self.leaf,
            ordinal: self.ordinal.replace(self.ordinal.get() + 1),
            effect,
        };
        let variant = match self.planned.and_then(|planned| planned.choices.get(&id)) {
            Some(Choice::Draw(variant)) => Some(*variant),
            Some(Choice::Wait) => None,
            None => OfferedVariant::most_preferred(&definition.effect.variants(
                command,
                recording.target(),
                &self.registry.programs,
            ))
            .map(|offered| offered.variant),
        };
        let label = self.planned.and_then(|planned| planned.labels.get(&id));
        let first_draws = (self.planned)
            .and_then(|planned| planned.first_draws.get(&id))
            .map_or(&[][..], Vec::as_slice);
        let record = |leaf: &mut LeafDraft, variant| {
            definition.effect.record(command, variant, recording, leaf)
        };
        Some(variant.map_or(Ok(()), |variant| {
            match label {
                Some(label) => record_timed(leaf, *label, |timed| record(timed, variant)),
                None => record(leaf, variant),
            }?;
            for (unseen, label) in first_draws {
                let mut measured = Ok(());
                leaf.discarded(|scratch| {
                    measured = record_timed(scratch, *label, |timed| record(timed, *unseen));
                });
                if let Err(_the_chosen_draw_stands) = measured {
                    let key = DrawTimeKey {
                        draw: id,
                        variant: *unseen,
                    };
                    self.unmeasurable.borrow_mut().push(key);
                }
            }
            Ok(())
        }))
    }
}

fn record_timed(
    leaf: &mut LeafDraft,
    label: TimingLabel,
    record: impl FnOnce(&mut LeafDraft) -> Result<(), BridgeError>,
) -> Result<(), BridgeError> {
    let mut recorded = Ok(());
    leaf.timed(label, |timed| recorded = record(timed));
    recorded
}

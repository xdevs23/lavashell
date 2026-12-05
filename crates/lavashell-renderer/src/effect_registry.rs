// SPDX-License-Identifier: GPL-3.0-only

mod backdrop;
#[cfg(test)]
mod tests;

use crate::bridge::{BridgeError, Recording};
use lavashell_core::scene::DrawCommand;
use lavashell_draw::{LeafDraft, ProgramLayer};
use lavashell_effect_quality::{EffectId, OfferedVariant};
use lavashell_store::Store;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) use backdrop::register as register_backdrop;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawTarget {
    pub pixels_per_dp: f64,
}

pub(crate) trait Effect: Send + Sync {
    type Variant;

    fn variants(
        &self,
        command: &DrawCommand,
        target: DrawTarget,
        programs: &ProgramLayer,
    ) -> Vec<OfferedVariant<Self::Variant>>;

    fn record(
        &self,
        command: &DrawCommand,
        variant: Self::Variant,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError>;
}

trait RecordsPreferredVariant: Send + Sync {
    fn record_preferred(
        &self,
        command: &DrawCommand,
        programs: &ProgramLayer,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError>;
}

impl<E: Effect> RecordsPreferredVariant for E {
    fn record_preferred(
        &self,
        command: &DrawCommand,
        programs: &ProgramLayer,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let offered = self.variants(command, recording.target(), programs);
        OfferedVariant::most_preferred(offered).map_or(Ok(()), |variant| {
            self.record(command, variant, recording, leaf)
        })
    }
}

type Matcher = fn(&DrawCommand) -> bool;

#[derive(Clone)]
struct Definition {
    accepts: Matcher,
    effect: Arc<dyn RecordsPreferredVariant>,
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
    pub fn registered_in(registered: &Store, programs: ProgramLayer) -> Result<Self, crate::Error> {
        let registry = Self {
            programs,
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

    fn definition_of(&self, command: &DrawCommand) -> Option<&Definition> {
        if command.is_structural() {
            return None;
        }
        (self.definitions.values()).find(|definition| (definition.accepts)(command))
    }

    pub fn record(
        &self,
        command: &DrawCommand,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Option<Result<(), BridgeError>> {
        let definition = self.definition_of(command)?;
        Some((definition.effect).record_preferred(command, &self.programs, recording, leaf))
    }
}

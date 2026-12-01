// SPDX-License-Identifier: GPL-3.0-only
use crate::layer_surface::{LayerSurface, Visibility};
use crate::view_definition::ViewDefinition;
use lavashell_core::output::MonitorInfo;
use lavashell_core::platform::PlatformFacts;
use lavashell_core::reactive::State;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::Ui;
use lavashell_core::view::View;
use lavashell_platform::OutputId;
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct Layer {
    surface: LayerSurface,
    views: ViewDefinition,
}

impl Layer {
    pub fn new(surface: LayerSurface, compose: impl FnMut(&mut Ui) + 'static) -> Self {
        Self {
            surface,
            views: ViewDefinition::new(compose),
        }
    }

    pub(crate) fn surface(&self) -> &LayerSurface {
        &self.surface
    }

    pub(crate) fn view(&self, platform: PlatformFacts) -> View {
        self.views.view(platform)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    Hidden,
    Shown(SurfaceId),
    Lost,
}

#[derive(Debug, PartialEq, Eq)]
enum SlotChange {
    Open,
    Close(SurfaceId),
}

struct Slot {
    layer: Layer,
    state: SlotState,
}

impl Slot {
    fn new(layer: Layer) -> Self {
        Self {
            layer,
            state: SlotState::Hidden,
        }
    }

    fn change(&mut self) -> Option<SlotChange> {
        match (self.state, self.layer.surface.visibility.shown()) {
            (SlotState::Hidden, true) => Some(SlotChange::Open),
            (SlotState::Shown(surface), false) => {
                self.state = SlotState::Hidden;
                Some(SlotChange::Close(surface))
            }
            (SlotState::Lost, false) => {
                self.state = SlotState::Hidden;
                None
            }
            (SlotState::Hidden, false) | (SlotState::Shown(_) | SlotState::Lost, true) => None,
        }
    }

    fn opened(&mut self, surface: SurfaceId) {
        self.state = SlotState::Shown(surface);
    }

    fn forget(&mut self, surface: SurfaceId) {
        if self.state == SlotState::Shown(surface) {
            self.state = SlotState::Lost;
        }
    }

    fn retry(&mut self) {
        if self.state == SlotState::Lost {
            self.state = SlotState::Hidden;
        }
    }

    fn shown(&self) -> Option<SurfaceId> {
        match self.state {
            SlotState::Shown(surface) => Some(surface),
            SlotState::Hidden | SlotState::Lost => None,
        }
    }

    fn follows_a_condition(&self) -> bool {
        matches!(self.layer.surface.visibility, Visibility::When(_))
    }

    fn closed_for_good(&self) -> bool {
        self.state == SlotState::Lost && !self.follows_a_condition()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlotKey {
    output: Option<OutputId>,
    index: usize,
}

impl SlotKey {
    pub(crate) fn output(self) -> Option<OutputId> {
        self.output
    }
}

pub(crate) struct LayerOpening {
    pub slot: SlotKey,
    pub layer: Layer,
}

#[derive(Default)]
pub(crate) struct LayerChanges {
    pub closed: Vec<SurfaceId>,
    pub opening: Vec<LayerOpening>,
}

impl LayerChanges {
    fn collect(&mut self, output: Option<OutputId>, slots: &mut [Slot]) {
        for (index, slot) in slots.iter_mut().enumerate() {
            match slot.change() {
                Some(SlotChange::Open) => self.opening.push(LayerOpening {
                    slot: SlotKey { output, index },
                    layer: slot.layer.clone(),
                }),
                Some(SlotChange::Close(surface)) => self.closed.push(surface),
                None => {}
            }
        }
    }
}

type Factory = Box<dyn FnMut(State<MonitorInfo>) -> Vec<Layer>>;

struct OutputGroup {
    info: State<MonitorInfo>,
    slots: Vec<Slot>,
}

pub(crate) struct LayersPerOutput {
    factory: Factory,
    groups: BTreeMap<OutputId, OutputGroup>,
}

impl LayersPerOutput {
    pub(crate) fn new(factory: impl FnMut(State<MonitorInfo>) -> Vec<Layer> + 'static) -> Self {
        Self {
            factory: Box::new(factory),
            groups: BTreeMap::new(),
        }
    }
}

pub(crate) struct Layers {
    standalone: Vec<Slot>,
    per_output: Option<LayersPerOutput>,
}

impl Layers {
    pub(crate) fn new(per_output: Option<LayersPerOutput>) -> Self {
        Self {
            standalone: Vec::new(),
            per_output,
        }
    }

    pub(crate) fn add(&mut self, layer: Layer) {
        self.standalone.push(Slot::new(layer));
    }

    pub(crate) fn changes(&mut self) -> LayerChanges {
        self.standalone.retain(|slot| !slot.closed_for_good());
        let mut changes = LayerChanges::default();
        changes.collect(None, &mut self.standalone);
        for (&output, group) in self.groups_mut() {
            changes.collect(Some(output), &mut group.slots);
        }
        changes
    }

    pub(crate) fn opened(&mut self, key: SlotKey, surface: SurfaceId) {
        let slots = match key.output {
            None => Some(&mut self.standalone),
            Some(output) => (self.per_output.as_mut())
                .and_then(|per_output| per_output.groups.get_mut(&output))
                .map(|group| &mut group.slots),
        };
        if let Some(slot) = slots.and_then(|slots| slots.get_mut(key.index)) {
            slot.opened(surface);
        }
    }

    pub(crate) fn forget_surface(&mut self, surface: SurfaceId) {
        for slot in self.slots_mut() {
            slot.forget(surface);
        }
    }

    pub(crate) fn output_updated(&mut self, output: OutputId, info: Option<MonitorInfo>) {
        let (Some(per_output), Some(info)) = (&mut self.per_output, info) else {
            return;
        };
        if let Some(group) = per_output.groups.get_mut(&output) {
            group.info.set(info);
            group.slots.iter_mut().for_each(Slot::retry);
            return;
        }
        let info = State::new(info);
        let slots = (per_output.factory)(info.clone())
            .into_iter()
            .map(Slot::new)
            .collect();
        let _replaced_group = per_output
            .groups
            .insert(output, OutputGroup { info, slots });
    }

    #[must_use]
    pub(crate) fn output_removed(&mut self, output: OutputId) -> Vec<SurfaceId> {
        (self.per_output.as_mut())
            .and_then(|per_output| per_output.groups.remove(&output))
            .into_iter()
            .flat_map(|group| group.slots)
            .filter_map(|slot| slot.shown())
            .collect()
    }

    pub(crate) fn keeps_run_going(&self) -> bool {
        self.per_output.is_some() || self.standalone.iter().any(Slot::follows_a_condition)
    }

    fn groups_mut(&mut self) -> impl Iterator<Item = (&OutputId, &mut OutputGroup)> {
        (self.per_output.iter_mut()).flat_map(|per_output| per_output.groups.iter_mut())
    }

    fn slots_mut(&mut self) -> impl Iterator<Item = &mut Slot> {
        let Self {
            standalone,
            per_output,
        } = self;
        let grouped = (per_output.iter_mut())
            .flat_map(|per_output| per_output.groups.values_mut())
            .flat_map(|group| group.slots.iter_mut());
        standalone.iter_mut().chain(grouped)
    }
}

#[cfg(test)]
mod tests;

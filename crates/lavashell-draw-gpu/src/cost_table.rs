// SPDX-License-Identifier: GPL-3.0-only
use crate::workload::WorkloadTracker;
use lavashell_draw_shaders::{MenuGroup, MenuGroups, Partition, ShaderFeatures};
use lavashell_enum_values::FlagSet;
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::time::Duration;

const PERCENT_OF_THE_COST_A_SWITCH_HAS_TO_SAVE: u128 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostTable {
    probe_pixels: NonZeroU64,
    drawing: HashMap<(MenuGroup, MenuGroup), Duration>,
    switching: HashMap<MenuGroup, Duration>,
}

impl CostTable {
    #[must_use]
    pub fn new(probe_pixels: NonZeroU64) -> Self {
        Self {
            probe_pixels,
            drawing: HashMap::new(),
            switching: HashMap::new(),
        }
    }

    pub fn set_drawing(&mut self, group: MenuGroup, class: MenuGroup, time: Duration) {
        self.drawing.extend([((group, class), time)]);
    }

    pub fn set_switching(&mut self, group: MenuGroup, time: Duration) {
        self.switching.extend([(group, time)]);
    }

    #[must_use]
    pub const fn probe_pixels(&self) -> NonZeroU64 {
        self.probe_pixels
    }

    pub fn drawing(&self) -> impl Iterator<Item = (MenuGroup, MenuGroup, Duration)> + '_ {
        (MenuGroup::ALL.into_iter()).flat_map(move |group| {
            (MenuGroup::ALL.into_iter())
                .filter_map(move |class| Some((group, class, self.drawing_of(group, class)?)))
        })
    }

    pub fn switching(&self) -> impl Iterator<Item = (MenuGroup, Duration)> + '_ {
        (MenuGroup::ALL.into_iter()).filter_map(|group| Some((group, self.switching_of(group)?)))
    }

    #[must_use]
    pub fn prices_every_served_class(&self) -> bool {
        MenuGroup::ALL.into_iter().all(|group| {
            let switches_priced = group == MenuGroup::Full || self.switching_of(group).is_some();
            let served = (MenuGroup::ALL.into_iter())
                .filter(|class| group.group().serves(class.group().features()));
            switches_priced && { served }.all(|class| self.drawing_of(group, class).is_some())
        })
    }

    #[must_use]
    pub fn drawing_of(&self, group: MenuGroup, class: MenuGroup) -> Option<Duration> {
        self.drawing.get(&(group, class)).copied()
    }

    fn drawing_nanos(&self, menu: MenuGroup, needs: ShaderFeatures) -> Option<u128> {
        (self.drawing_of(menu, MenuGroup::class_of(needs))).map(|time| time.as_nanos())
    }

    #[must_use]
    pub fn switching_of(&self, group: MenuGroup) -> Option<Duration> {
        self.switching.get(&group).copied()
    }

    fn switching_nanos(&self, group: MenuGroup) -> u128 {
        self.switching_of(group).map_or(0, |time| time.as_nanos())
    }

    fn switch_nanos(&self, earlier: MenuGroup, later: MenuGroup) -> u128 {
        match (earlier, later) {
            _ if earlier == later => 0,
            (MenuGroup::Full, group) | (group, MenuGroup::Full) => self.switching_nanos(group),
            (earlier, later) => {
                u128::midpoint(self.switching_nanos(earlier), self.switching_nanos(later))
            }
        }
    }

    #[must_use]
    pub fn partition(&self, members: MenuGroups) -> Partition {
        Partition::of(members, |menu, needs| self.drawing_nanos(menu, needs))
    }

    #[must_use]
    pub fn modelled_cost(&self, partition: &Partition, workload: &WorkloadTracker) -> u128 {
        let probe_pixels = u128::from(self.probe_pixels.get());
        let drawing: u128 = (workload.pixels())
            .filter_map(|(needs, pixels)| {
                let nanos = self.drawing_nanos(partition.menu_of(needs), needs)?;
                Some(u128::from(pixels) * nanos / probe_pixels)
            })
            .sum();
        let switching: u128 = (workload.adjacent())
            .map(|(earlier, later, count)| {
                let switch =
                    self.switch_nanos(partition.menu_of(earlier), partition.menu_of(later));
                u128::from(count) * switch
            })
            .sum();
        drawing + switching
    }

    #[must_use]
    pub fn cheaper_partition(
        &self,
        current: &Partition,
        workload: &WorkloadTracker,
    ) -> Option<Partition> {
        let current_cost = self.modelled_cost(current, workload);
        let (best_cost, _members, best) = MenuGroups::partitions()
            .map(|members| {
                let partition = self.partition(members);
                let cost = self.modelled_cost(&partition, workload);
                (cost, partition.members().iter().count(), partition)
            })
            .min_by_key(|&(cost, members, _)| (cost, members))?;
        let kept = 100 - PERCENT_OF_THE_COST_A_SWITCH_HAS_TO_SAVE;
        let saves_enough = best_cost < current_cost && best_cost * 100 <= current_cost * kept;
        (best != *current && saves_enough).then_some(best)
    }
}

#[cfg(test)]
mod tests;

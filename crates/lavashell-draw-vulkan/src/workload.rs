// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::programs::Brushing;
use crate::shader_groups::ShaderFeatures;
use lavashell_draw::PixelRange;
use lavashell_enum_values::{FlagSet, SubsetTable};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DrawnShading {
    pub(crate) brushing: Brushing,
    pub(crate) route: BlendRoute,
    pub(crate) needs: ShaderFeatures,
}

pub(crate) struct WorkloadTracker {
    pixels: SubsetTable<ShaderFeatures, u64>,
    adjacent: SubsetTable<ShaderFeatures, SubsetTable<ShaderFeatures, u64>>,
    drawn: HashSet<DrawnShading>,
}

impl Default for WorkloadTracker {
    fn default() -> Self {
        Self {
            pixels: SubsetTable::filled(0),
            adjacent: SubsetTable::filled(SubsetTable::filled(0)),
            drawn: HashSet::new(),
        }
    }
}

fn pixels_in(range: &PixelRange) -> u64 {
    let span = |edges: &std::ops::Range<u32>| u64::from(edges.end.saturating_sub(edges.start));
    span(&range.columns) * span(&range.rows)
}

impl WorkloadTracker {
    pub(crate) fn count_drawn(&mut self, shading: DrawnShading, drawn: Option<&PixelRange>) {
        let pixels = &mut self.pixels[shading.needs];
        *pixels = pixels.saturating_add(drawn.map_or(0, pixels_in));
        let _seen_before = self.drawn.insert(shading);
    }

    pub(crate) fn count_adjacent(&mut self, earlier: ShaderFeatures, later: ShaderFeatures) {
        if earlier != later {
            let count = &mut self.adjacent[earlier][later];
            *count = count.saturating_add(1);
        }
    }

    pub(crate) fn pixels(&self) -> impl Iterator<Item = (ShaderFeatures, u64)> + '_ {
        ShaderFeatures::subsets()
            .map(|needs| (needs, self.pixels[needs]))
            .filter(|&(_, pixels)| pixels > 0)
    }

    pub(crate) fn adjacent(
        &self,
    ) -> impl Iterator<Item = (ShaderFeatures, ShaderFeatures, u64)> + '_ {
        ShaderFeatures::subsets().flat_map(move |earlier| {
            ShaderFeatures::subsets()
                .map(move |later| (earlier, later, self.adjacent[earlier][later]))
                .filter(|&(_, _, count)| count > 0)
        })
    }

    pub(crate) fn drawn(&self) -> impl Iterator<Item = DrawnShading> + '_ {
        self.drawn.iter().copied()
    }

    pub(crate) fn restart(&mut self) {
        self.pixels.fill(0);
        self.adjacent.fill(SubsetTable::filled(0));
        self.drawn.clear();
    }
}

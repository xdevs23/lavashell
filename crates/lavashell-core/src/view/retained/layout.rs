// SPDX-License-Identifier: GPL-3.0-only
use super::Retained;
use crate::geometry::{Constraints, Size};
use crate::reactive::Phase;
use crate::ui::{NodeId, Part};
use crate::units::Dp;
use crate::view::component::{collect_descendants, index_of};
use crate::view::layout::{Layout, Measuring};
use crate::view::{TextMeasurer, View};
use lavashell_enum_values::FlagSet;
use std::collections::BTreeSet;

#[derive(Clone)]
pub(super) struct Measured {
    constraints: Constraints,
    reads: Vec<OutsideRead>,
    result: Size,
    pub nodes: Vec<(NodeId, Layout)>,
}

#[derive(Clone, Copy)]
enum OutsideRead {
    Size(NodeId, Size),
    NaturalWidth(NodeId, Dp),
}

impl<T: TextMeasurer> Measuring<'_, T> {
    pub(in crate::view) fn reuse_layout(
        &mut self,
        cache: &Retained,
        index: usize,
        constraints: Constraints,
    ) -> Option<Size> {
        let nodes = self.nodes;
        let mut indices = BTreeSet::new();
        collect_descendants(nodes, index, &mut indices);
        let layout_dirty = indices.iter().any(|i| {
            nodes[*i].component.as_ref().is_some_and(|c| {
                c.scope.dirty().contains(Phase::Layout)
                    || c.scope.dirty().contains(Phase::Composition)
            })
        });
        if layout_dirty {
            return None;
        }
        let id = nodes[index].id;
        let cached = (cache.layouts.get(&id)).filter(|c| c.constraints == constraints)?;
        if !cached.reads.iter().all(|&read| self.reads_the_same(read)) {
            return None;
        }
        for (id, layout) in &cached.nodes {
            if let Some(i) = index_of(nodes, *id) {
                self.layout[i] = layout.clone();
                self.filled[i] = true;
            }
        }
        self.reused += 1;
        Some(cached.result)
    }

    fn reads_the_same(&mut self, read: OutsideRead) -> bool {
        match read {
            OutsideRead::Size(id, size) => {
                index_of(self.nodes, id).is_some_and(|i| self.layout[i].size == size)
            }
            OutsideRead::NaturalWidth(id, width) => {
                let graph = self.graph;
                index_of(self.nodes, id).is_some_and(|i| {
                    graph.read_by_probe(i).all(|read| self.filled[read])
                        && self.natural_width_at(i) == width
                })
            }
        }
    }
}

impl View {
    pub(in crate::view) fn record_layouts(&mut self, components: Vec<(usize, Constraints)>) {
        for (index, constraints) in components {
            let mut indices = BTreeSet::new();
            collect_descendants(&self.nodes, index, &mut indices);
            let nodes = indices
                .iter()
                .map(|i| (self.nodes[*i].id, self.layout[*i].clone()))
                .collect();
            let reads = (self.graph.read_into(&indices))
                .filter_map(|(source, part)| self.outside_read(source, part))
                .collect();
            let _layout_of_the_previous_frame = self.retained.layouts.insert(
                self.nodes[index].id,
                Measured {
                    constraints,
                    reads,
                    result: self.layout[index].size,
                    nodes,
                },
            );
            self.stats.measured_components += 1;
        }
    }

    fn outside_read(&self, source: usize, part: Part) -> Option<OutsideRead> {
        let (id, layout) = (self.nodes[source].id, &self.layout[source]);
        match part {
            Part::NaturalWidth => {
                (layout.natural_width).map(|width| OutsideRead::NaturalWidth(id, width))
            }
            _ => Some(OutsideRead::Size(id, layout.size)),
        }
    }
}

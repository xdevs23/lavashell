// SPDX-License-Identifier: GPL-3.0-only
use super::recorder::{PassLoad, RenderedPass};
use crate::pixel_ranges::{covers_no_pixels, overlap};
use lavashell_draw::PixelRange;
use std::ops::Range;

pub(super) struct DrawCluster<Draw> {
    pub(super) written: PixelRange,
    pub(super) draws: Vec<Draw>,
}

struct Cluster<Draw> {
    written: PixelRange,
    draws: Vec<(usize, Draw)>,
    backdrop: bool,
}

pub(super) struct DrawClusters<Draw> {
    clusters: Vec<Cluster<Draw>>,
    next_order: usize,
}

fn ranges_overlap(a: &PixelRange, b: &PixelRange) -> bool {
    !covers_no_pixels(&overlap(a, b))
}

fn union_span(a: &Range<u32>, b: &Range<u32>) -> Range<u32> {
    a.start.min(b.start)..a.end.max(b.end)
}

fn union_range(a: &PixelRange, b: &PixelRange) -> PixelRange {
    PixelRange {
        columns: union_span(&a.columns, &b.columns),
        rows: union_span(&a.rows, &b.rows),
    }
}

impl<Draw> DrawClusters<Draw> {
    pub(super) const fn new() -> Self {
        Self {
            clusters: Vec::new(),
            next_order: 0,
        }
    }

    pub(super) fn push_backdrop(&mut self, draw: Draw, scissor: PixelRange) {
        self.push_merging(draw, scissor, true);
    }

    pub(super) fn push_following(&mut self, draw: Draw, scissor: PixelRange) {
        if covers_no_pixels(&scissor) {
            return;
        }
        if self
            .clusters
            .iter()
            .any(|cluster| ranges_overlap(&cluster.written, &scissor))
        {
            self.push_merging(draw, scissor, false);
            return;
        }
        if let Some(index) = self.reusable_non_backdrop(&scissor) {
            let order = self.take_order();
            let cluster = &mut self.clusters[index];
            cluster.written = union_range(&cluster.written, &scissor);
            cluster.draws.push((order, draw));
            return;
        }
        let order = self.take_order();
        self.clusters.push(Cluster {
            written: scissor,
            draws: vec![(order, draw)],
            backdrop: false,
        });
    }

    pub(super) fn take_overlapping<'region>(
        &mut self,
        regions: impl IntoIterator<Item = &'region PixelRange>,
    ) -> Vec<DrawCluster<Draw>> {
        let regions: Vec<&PixelRange> = regions.into_iter().collect();
        let mut taken = Vec::new();
        let mut kept = Vec::with_capacity(self.clusters.len());
        for cluster in self.clusters.drain(..) {
            let overlaps = regions
                .iter()
                .any(|region| ranges_overlap(&cluster.written, region));
            if overlaps {
                taken.push(cluster.into_draw_cluster());
            } else {
                kept.push(cluster);
            }
        }
        self.clusters = kept;
        taken
    }

    pub(super) fn take_all(&mut self) -> Vec<DrawCluster<Draw>> {
        self.clusters
            .drain(..)
            .map(Cluster::into_draw_cluster)
            .collect()
    }

    const fn take_order(&mut self) -> usize {
        let order = self.next_order;
        self.next_order += 1;
        order
    }

    fn reusable_non_backdrop(&self, scissor: &PixelRange) -> Option<usize> {
        self.clusters
            .iter()
            .enumerate()
            .filter(|(_, cluster)| !cluster.backdrop)
            .find_map(|(index, cluster)| {
                let expanded = union_range(&cluster.written, scissor);
                let collides = self
                    .clusters
                    .iter()
                    .enumerate()
                    .any(|(other_index, other)| {
                        other_index != index && ranges_overlap(&expanded, &other.written)
                    });
                (!collides).then_some(index)
            })
    }

    fn push_merging(&mut self, draw: Draw, scissor: PixelRange, backdrop: bool) {
        if covers_no_pixels(&scissor) {
            return;
        }
        let order = self.take_order();
        let mut merged_written = scissor;
        let mut merged_draws = vec![(order, draw)];
        let mut merged_backdrop = backdrop;
        let mut insert_at = self.clusters.len();
        loop {
            let mut changed = false;
            let mut kept = Vec::with_capacity(self.clusters.len());
            for cluster in self.clusters.drain(..) {
                if ranges_overlap(&cluster.written, &merged_written) {
                    insert_at = insert_at.min(kept.len());
                    merged_written = union_range(&merged_written, &cluster.written);
                    merged_draws.extend(cluster.draws);
                    merged_backdrop = merged_backdrop || cluster.backdrop;
                    changed = true;
                } else {
                    kept.push(cluster);
                }
            }
            self.clusters = kept;
            if !changed {
                break;
            }
        }
        merged_draws.sort_by_key(|(draw_order, _)| *draw_order);
        self.clusters.insert(
            insert_at.min(self.clusters.len()),
            Cluster {
                written: merged_written,
                draws: merged_draws,
                backdrop: merged_backdrop,
            },
        );
    }
}

impl<Draw> DrawCluster<Draw> {
    pub(super) fn into_pass(self) -> RenderedPass<Draw> {
        RenderedPass {
            load: PassLoad::Keep,
            draws: self.draws,
            written: self.written,
        }
    }
}

impl<Draw> Cluster<Draw> {
    fn into_draw_cluster(self) -> DrawCluster<Draw> {
        DrawCluster {
            written: self.written,
            draws: self.draws.into_iter().map(|(_, draw)| draw).collect(),
        }
    }
}

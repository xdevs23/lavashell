// SPDX-License-Identifier: GPL-3.0-only
use crate::pixel_ranges::{covers_no_pixels, non_empty_overlap};
use lavashell_draw::PixelRange;
use std::ops::Range;

pub(crate) struct DrawCluster<Item> {
    pub(crate) written: PixelRange,
    pub(crate) items: Vec<Item>,
}

struct Cluster<Item> {
    written: PixelRange,
    items: Vec<(usize, Item)>,
    backdrop: bool,
}

pub(crate) struct DrawClusters<Item> {
    clusters: Vec<Cluster<Item>>,
    next_order: usize,
}

enum ClusterOverlap {
    None,
    Single(usize),
    Multiple,
}

fn ranges_overlap(a: &PixelRange, b: &PixelRange) -> bool {
    non_empty_overlap(a, b).is_some()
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

impl<Item> DrawClusters<Item> {
    pub(crate) const fn new() -> Self {
        Self {
            clusters: Vec::new(),
            next_order: 0,
        }
    }

    pub(crate) fn seed_backdrop(&mut self, written: PixelRange) {
        self.push_merging(None, written, true);
    }

    pub(crate) fn push_backdrop(&mut self, item: Item, written: PixelRange) {
        self.push_merging(Some(item), written, true);
    }

    pub(crate) fn push_following(&mut self, item: Item, written: PixelRange) {
        if covers_no_pixels(&written) {
            return;
        }
        match self.classify_overlap(&written) {
            ClusterOverlap::None => {
                if let Some(index) = self.reusable_non_backdrop(&written) {
                    let order = self.take_order();
                    let cluster = &mut self.clusters[index];
                    cluster.written = union_range(&cluster.written, &written);
                    cluster.items.push((order, item));
                    return;
                }
                let order = self.take_order();
                self.clusters.push(Cluster {
                    written,
                    items: vec![(order, item)],
                    backdrop: false,
                });
            }
            ClusterOverlap::Single(index) => {
                self.push_into_single_or_merge(index, Some(item), written, false);
            }
            ClusterOverlap::Multiple => {
                self.merge_into_clusters(Some(item), written, false);
            }
        }
    }

    pub(crate) fn take_overlapping<'region>(
        &mut self,
        regions: impl IntoIterator<Item = &'region PixelRange>,
    ) -> Vec<DrawCluster<Item>> {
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

    pub(crate) fn take_all(&mut self) -> Vec<DrawCluster<Item>> {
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

    fn classify_overlap(&self, written: &PixelRange) -> ClusterOverlap {
        let mut hit = ClusterOverlap::None;
        for (index, cluster) in self.clusters.iter().enumerate() {
            if ranges_overlap(&cluster.written, written) {
                match hit {
                    ClusterOverlap::None => hit = ClusterOverlap::Single(index),
                    ClusterOverlap::Single(_first) => return ClusterOverlap::Multiple,
                    ClusterOverlap::Multiple => return ClusterOverlap::Multiple,
                }
            }
        }
        hit
    }

    fn overlaps_other_cluster(&self, index: usize, written: &PixelRange) -> bool {
        self.clusters
            .iter()
            .enumerate()
            .any(|(other_index, other)| {
                other_index != index && ranges_overlap(written, &other.written)
            })
    }

    fn reusable_non_backdrop(&self, written: &PixelRange) -> Option<usize> {
        self.clusters
            .iter()
            .enumerate()
            .filter(|(_index, cluster)| !cluster.backdrop)
            .find_map(|(index, cluster)| {
                let expanded = union_range(&cluster.written, written);
                (!self.overlaps_other_cluster(index, &expanded)).then_some(index)
            })
    }

    fn push_merging(&mut self, item: Option<Item>, written: PixelRange, backdrop: bool) {
        if covers_no_pixels(&written) {
            return;
        }
        match self.classify_overlap(&written) {
            ClusterOverlap::None => {
                let items = match item {
                    Some(item) => vec![(self.take_order(), item)],
                    None => Vec::new(),
                };
                self.clusters.push(Cluster {
                    written,
                    items,
                    backdrop,
                });
            }
            ClusterOverlap::Single(index) => {
                self.push_into_single_or_merge(index, item, written, backdrop);
            }
            ClusterOverlap::Multiple => {
                self.merge_into_clusters(item, written, backdrop);
            }
        }
    }

    fn push_into_single_or_merge(
        &mut self,
        index: usize,
        item: Option<Item>,
        written: PixelRange,
        backdrop: bool,
    ) {
        let expanded = union_range(&self.clusters[index].written, &written);
        if !self.overlaps_other_cluster(index, &expanded) {
            let entry = item.map(|item| (self.take_order(), item));
            let cluster = &mut self.clusters[index];
            cluster.written = expanded;
            cluster.backdrop = cluster.backdrop || backdrop;
            if let Some(entry) = entry {
                cluster.items.push(entry);
            }
            return;
        }
        self.merge_into_clusters(item, written, backdrop);
    }

    fn merge_into_clusters(&mut self, item: Option<Item>, written: PixelRange, backdrop: bool) {
        let mut merged_written = written;
        let mut merged_items = match item {
            Some(item) => vec![(self.take_order(), item)],
            None => Vec::new(),
        };
        let mut merged_backdrop = backdrop;
        let mut insert_at = self.clusters.len();
        loop {
            let mut changed = false;
            let mut kept = Vec::with_capacity(self.clusters.len());
            for cluster in self.clusters.drain(..) {
                if ranges_overlap(&cluster.written, &merged_written) {
                    insert_at = insert_at.min(kept.len());
                    merged_written = union_range(&merged_written, &cluster.written);
                    merged_items.extend(cluster.items);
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
        merged_items.sort_by_key(|(item_order, _item)| *item_order);
        self.clusters.insert(
            insert_at.min(self.clusters.len()),
            Cluster {
                written: merged_written,
                items: merged_items,
                backdrop: merged_backdrop,
            },
        );
    }
}

impl<Item> Cluster<Item> {
    fn into_draw_cluster(self) -> DrawCluster<Item> {
        DrawCluster {
            written: self.written,
            items: self.items.into_iter().map(|(_order, item)| item).collect(),
        }
    }
}

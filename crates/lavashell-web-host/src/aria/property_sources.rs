// SPDX-License-Identifier: GPL-3.0-only
use accesskit::NodeId;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub(super) struct PropertySources {
    sources: BTreeMap<NodeId, Vec<NodeId>>,
    readers: BTreeMap<NodeId, BTreeSet<NodeId>>,
}

impl PropertySources {
    pub(super) fn readers_of<'a>(
        &self,
        sources: impl IntoIterator<Item = &'a NodeId>,
    ) -> BTreeSet<NodeId> {
        (sources.into_iter())
            .filter_map(|source| self.readers.get(source))
            .flatten()
            .copied()
            .collect()
    }

    pub(super) fn change(&mut self, reader: NodeId, sources: Vec<NodeId>) {
        self.forget(reader);
        for source in &sources {
            self.readers.entry(*source).or_default().extend([reader]);
        }
        if !sources.is_empty() {
            self.sources.extend([(reader, sources)]);
        }
    }

    pub(super) fn forget(&mut self, reader: NodeId) {
        for source in self.sources.remove(&reader).into_iter().flatten() {
            if let Entry::Occupied(mut readers) = self.readers.entry(source) {
                readers.get_mut().retain(|kept| *kept != reader);
                if readers.get().is_empty() {
                    drop(readers.remove());
                }
            }
        }
    }
}

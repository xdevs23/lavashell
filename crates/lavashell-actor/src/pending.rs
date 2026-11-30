// SPDX-License-Identifier: GPL-3.0-only
use crate::{Merge, MergeEffect};
use std::collections::{BTreeMap, HashMap};
use std::mem;

#[derive(Clone, Copy)]
pub(crate) enum Fence {
    NamedKey,
    EveryKey,
}

pub(crate) struct Pending<T: Merge> {
    fence: Fence,
    items: BTreeMap<u64, T>,
    index: HashMap<T::Key, u64>,
    next_position: u64,
    appended_items: usize,
}

impl<T: Merge> Pending<T> {
    pub(crate) fn new(fence: Fence) -> Self {
        Self {
            fence,
            items: BTreeMap::new(),
            index: HashMap::new(),
            next_position: 0,
            appended_items: 0,
        }
    }

    pub(crate) fn push(&mut self, item: T) {
        match item.effect() {
            MergeEffect::Overwrites(key) => self.overwrite(key, item),
            MergeEffect::OverwritesAndFences { key, fenced } => {
                self.fence(&fenced);
                self.overwrite(key, item);
            }
            MergeEffect::Appends => self.append_fence(None, item),
            MergeEffect::Fences(key) => self.append_fence(Some(key), item),
        }
    }

    pub(crate) fn take(&mut self) -> Vec<T> {
        self.clear_index();
        self.appended_items = 0;
        self.next_position = 0;
        mem::take(&mut self.items).into_values().collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn appended_items(&self) -> usize {
        self.appended_items
    }

    fn overwrite(&mut self, key: T::Key, item: T) {
        let earlier = (self.index.insert(key, self.next_position))
            .and_then(|position| self.items.remove(&position));
        let merged = match earlier {
            Some(mut earlier) => {
                earlier.absorb(item);
                earlier
            }
            None => item,
        };
        self.place_last(merged);
    }

    fn append_fence(&mut self, key: Option<T::Key>, item: T) {
        self.appended_items += 1;
        match (self.fence, key) {
            (Fence::EveryKey, _) => self.clear_index(),
            (Fence::NamedKey, Some(key)) => self.fence(&key),
            (Fence::NamedKey, None) => {}
        }
        self.place_last(item);
    }

    fn place_last(&mut self, item: T) {
        let _no_item_waits_at_a_new_position = self.items.insert(self.next_position, item);
        self.next_position += 1;
    }

    fn fence(&mut self, key: &T::Key) {
        let _removed_position_is_not_needed = self.index.remove(key);
    }

    fn clear_index(&mut self) {
        if !self.index.is_empty() {
            self.index.clear();
        }
    }
}

#[cfg(test)]
mod tests;

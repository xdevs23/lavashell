// SPDX-License-Identifier: GPL-3.0-only
use super::{AtlasFormat, FormatPages, GlyphAtlas, ResidentMask, UsedCell};
use crate::glyph::AtlasMaskKey;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(super) struct UnsubmittedChanges {
    slots: HashMap<AtlasMaskKey, Option<ResidentMask>>,
    pages: HashMap<AtlasFormat, Option<FormatPages>>,
}

impl UnsubmittedChanges {
    pub(super) fn merge_later(&mut self, later: Self) {
        for (key, slot) in later.slots {
            if !self.slots.contains_key(&key) {
                self.slots.extend([(key, slot)]);
            }
        }
        for (format, page) in later.pages {
            if !self.pages.contains_key(&format) {
                self.pages.extend([(format, page)]);
            }
        }
    }
}

impl GlyphAtlas {
    pub(super) fn keep_slot_before_change(&mut self, key: AtlasMaskKey) {
        if !self.unsubmitted.slots.contains_key(&key) {
            let previous = self.slots.get(&key).copied();
            self.unsubmitted.slots.extend([(key, previous)]);
        }
    }

    pub(super) fn keep_pages_before_change(&mut self, format: AtlasFormat) {
        if !self.unsubmitted.pages.contains_key(&format) {
            self.unsubmitted
                .pages
                .extend([(format, self.pages.get(&format).cloned())]);
        }
    }

    pub(super) fn undo_unsubmitted_changes(&mut self) {
        let UnsubmittedChanges { slots, pages } = std::mem::take(&mut self.unsubmitted);
        for (format, before) in pages {
            match before {
                Some(before) => self.pages.extend([(format, before)]),
                None => drop(self.pages.remove(&format)),
            }
        }
        for (key, before) in slots {
            if let Some(changed) = self.slots.remove(&key)
                && let Some(by_use) = self.by_last_use.get_mut(&changed.slot.format)
            {
                drop(by_use.remove(&changed.use_order()));
            }
            if let Some(before) = before {
                let used = UsedCell {
                    key: key.clone(),
                    room: before.room,
                };
                self.by_last_use
                    .entry(before.slot.format)
                    .or_default()
                    .extend([(before.use_order(), used)]);
                self.slots.extend([(key, before)]);
            }
        }
    }
}

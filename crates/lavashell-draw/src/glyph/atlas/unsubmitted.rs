// SPDX-License-Identifier: GPL-3.0-only
use super::{AtlasFormat, FormatPages, GlyphAtlas, ResidentMask, UsedCell};
use crate::glyph::GlyphMaskKey;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Debug, Default)]
pub(super) struct UnsubmittedChanges {
    slots: HashMap<GlyphMaskKey, Option<ResidentMask>>,
    pages: HashMap<AtlasFormat, Option<FormatPages>>,
}

impl GlyphAtlas {
    pub(super) fn keep_slot_before_change(&mut self, key: GlyphMaskKey) {
        if let Entry::Vacant(first_change) = self.unsubmitted.slots.entry(key) {
            let _kept = first_change.insert(self.slots.get(&key).copied());
        }
    }

    pub(super) fn keep_pages_before_change(&mut self, format: AtlasFormat) {
        if let Entry::Vacant(first_change) = self.unsubmitted.pages.entry(format) {
            let _kept = first_change.insert(self.pages.get(&format).cloned());
        }
    }

    pub(super) fn undo_unsubmitted_changes(&mut self) {
        let UnsubmittedChanges { slots, pages } = std::mem::take(&mut self.unsubmitted);
        for (format, before) in pages {
            let _changed_pages = match before {
                Some(before) => self.pages.insert(format, before),
                None => self.pages.remove(&format),
            };
        }
        for (key, before) in slots {
            if let Some(changed) = self.slots.remove(&key)
                && let Some(by_use) = self.by_last_use.get_mut(&changed.slot.format)
            {
                let _changed_use = by_use.remove(&changed.use_order());
            }
            if let Some(before) = before {
                let used = UsedCell {
                    key,
                    room: before.room,
                };
                let by_use = self.by_last_use.entry(before.slot.format).or_default();
                let _absent_after_the_change = by_use.insert(before.use_order(), used);
                let _absent_after_the_change = self.slots.insert(key, before);
            }
        }
    }
}

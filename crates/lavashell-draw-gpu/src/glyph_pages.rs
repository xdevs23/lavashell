// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use lavashell_draw::{AtlasFormat, AtlasSlot, GlyphAtlas};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AtlasPage {
    pub format: AtlasFormat,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskUpload {
    pub slot: AtlasSlot,
    pub offset: u64,
}

struct HeldPage<Page> {
    side: u32,
    page: Page,
}

pub struct GlyphPages<Page> {
    pages: HashMap<AtlasPage, HeldPage<Page>>,
}

impl AtlasPage {
    #[must_use]
    pub const fn of(slot: &AtlasSlot) -> Self {
        Self {
            format: slot.format,
            index: slot.page,
        }
    }
}

impl<Page> Default for GlyphPages<Page> {
    fn default() -> Self {
        Self {
            pages: HashMap::new(),
        }
    }
}

impl<Page> GlyphPages<Page> {
    pub fn keep_pages_of(&mut self, atlas: &GlyphAtlas) {
        self.pages
            .retain(|page, held| atlas.page_side(page.format, page.index) == Some(held.side));
    }

    pub fn page_of<Failure>(
        &mut self,
        slot: &AtlasSlot,
        create: impl FnOnce(AtlasFormat, u32) -> Result<Page, Failure>,
    ) -> Result<&Page, Failure> {
        let held = match self.pages.entry(AtlasPage::of(slot)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(missing) => missing.insert(HeldPage {
                side: slot.page_side,
                page: create(slot.format, slot.page_side)?,
            }),
        };
        Ok(&held.page)
    }

    pub fn page(&self, page: AtlasPage) -> Result<&Page, GpuDrawError> {
        (self.pages.get(&page))
            .map(|held| &held.page)
            .ok_or(GpuDrawError::AtlasPageNotHeld {
                format: page.format,
                page: page.index,
            })
    }
}

#[cfg(test)]
mod tests;

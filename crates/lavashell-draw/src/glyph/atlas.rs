// SPDX-License-Identifier: GPL-3.0-only
use super::{AtlasMaskKey, GlyphMask, GlyphMaskKey, GlyphMaskPixels};
use crate::FramesInFlight;
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use unsubmitted::UnsubmittedChanges;

mod unsubmitted;

const SIDE_HOLDING_MANY_GLYPHS: u32 = 512;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum AtlasFormat {
        R8,
        Rgba8,
        R16F,
        Rgba16F,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasSlot {
    pub format: AtlasFormat,
    pub page: usize,
    pub page_side: u32,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub mask_left: i32,
    pub mask_top: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtlasPlacement {
    Uploaded(AtlasSlot),
    Resident(AtlasSlot),
    LargerThanAPage,
}

pub trait GlyphAtlasHost {
    fn largest_image_side(&self) -> u32;

    fn frames_in_flight(&self) -> FramesInFlight;

    fn spare_memory_bytes(&self) -> Option<u64>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "the {masks_in_frame} glyph masks of one frame fill all {pages} atlas pages of the surface, \
     and the device has {spare_memory_bytes} bytes spare for another page of {page_bytes}"
)]
pub struct GlyphAtlasFull {
    pub format: AtlasFormat,
    pub pages: usize,
    pub masks_in_frame: usize,
    pub page_bytes: u64,
    pub spare_memory_bytes: u64,
}

#[derive(Debug)]
pub struct GlyphAtlas {
    largest_page_side: u32,
    frames: FramesInFlight,
    last_submitted: Option<u64>,
    spare_memory_bytes: Option<u64>,
    pages: HashMap<AtlasFormat, FormatPages>,
    slots: HashMap<AtlasMaskKey, ResidentMask>,
    by_last_use: HashMap<AtlasFormat, BTreeMap<UseOrder, UsedCell>>,
    unsubmitted: UnsubmittedChanges,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct UseOrder {
    last_used: u64,
    page: usize,
    top: u32,
    left: u32,
}

#[derive(Clone, Debug)]
struct UsedCell {
    key: AtlasMaskKey,
    room: [u32; 2],
}

#[derive(Clone, Debug, Default)]
struct FormatPages {
    pages: Vec<Option<Page>>,
    shelves_by_room: BTreeSet<ShelfRoom>,
    pages_by_room: BTreeSet<PageRoom>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ShelfRoom {
    height: u32,
    free_width: u32,
    page: usize,
    shelf: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PageRoom {
    free_height: u32,
    page: usize,
}

#[derive(Clone, Debug)]
struct Page {
    side: u32,
    shelves: Vec<Shelf>,
}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    top: u32,
    height: u32,
    filled: u32,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    page: usize,
    page_side: u32,
    left: u32,
    top: u32,
    room: [u32; 2],
}

#[derive(Clone, Copy, Debug)]
struct ResidentMask {
    slot: AtlasSlot,
    room: [u32; 2],
    last_used: u64,
}

impl ResidentMask {
    const fn use_order(&self) -> UseOrder {
        UseOrder {
            last_used: self.last_used,
            page: self.slot.page,
            top: self.slot.top,
            left: self.slot.left,
        }
    }
}

impl AtlasFormat {
    #[must_use]
    pub const fn of(pixels: &GlyphMaskPixels) -> Self {
        match pixels {
            GlyphMaskPixels::R8(_) => Self::R8,
            GlyphMaskPixels::Rgba8(_) => Self::Rgba8,
            GlyphMaskPixels::R16F(_) => Self::R16F,
            GlyphMaskPixels::Rgba16F(_) => Self::Rgba16F,
        }
    }

    const fn bytes_per_pixel(self) -> u64 {
        match self {
            Self::R8 => 1,
            Self::Rgba8 => 4,
            Self::R16F => 2,
            Self::Rgba16F => 8,
        }
    }
}

impl NamesNextStep for GlyphAtlasFull {
    fn next_step(&self) -> NextStep {
        NextStep::ChangeTheScene
    }
}

impl GlyphAtlas {
    #[must_use]
    pub fn new(host: &dyn GlyphAtlasHost) -> Self {
        Self {
            largest_page_side: host.largest_image_side(),
            frames: host.frames_in_flight(),
            last_submitted: None,
            spare_memory_bytes: host.spare_memory_bytes(),
            pages: HashMap::new(),
            slots: HashMap::new(),
            by_last_use: HashMap::new(),
            unsubmitted: UnsubmittedChanges::default(),
        }
    }

    #[must_use]
    pub const fn largest_page_side(&self) -> u32 {
        self.largest_page_side
    }

    #[must_use]
    pub fn page_count(&self, format: AtlasFormat) -> usize {
        self.pages
            .get(&format)
            .map_or(0, |pages| pages.pages.iter().flatten().count())
    }

    #[must_use]
    pub fn page_side(&self, format: AtlasFormat, page: usize) -> Option<u32> {
        let pages = self.pages.get(&format)?;
        pages.pages.get(page)?.as_ref().map(|page| page.side)
    }

    pub fn start_frame(&mut self, host: &dyn GlyphAtlasHost) {
        self.undo_unsubmitted_changes();
        self.frames = host.frames_in_flight();
        self.spare_memory_bytes = host.spare_memory_bytes();
    }

    pub fn commit_frame(&mut self) {
        self.unsubmitted = UnsubmittedChanges::default();
        self.last_submitted = Some(self.frames.drawing());
        self.drop_pages_outside_the_working_set();
    }

    fn in_the_working_set(&self, resident: &ResidentMask) -> bool {
        self.frames.may_still_read(resident.last_used)
            || self.last_submitted == Some(resident.last_used)
    }

    fn drop_pages_outside_the_working_set(&mut self) {
        let read_pages: HashSet<(AtlasFormat, usize)> = (self.slots.values())
            .filter(|resident| self.in_the_working_set(resident))
            .map(|resident| (resident.slot.format, resident.slot.page))
            .collect();
        for (format, pages) in &mut self.pages {
            pages.keep_only(|page| read_pages.contains(&(*format, page)));
        }
        let pages = &self.pages;
        let on_a_kept_page = |format: AtlasFormat, page: usize| {
            (pages.get(&format))
                .and_then(|pages| pages.pages.get(page))
                .is_some_and(Option::is_some)
        };
        (self.slots)
            .retain(|_key, resident| on_a_kept_page(resident.slot.format, resident.slot.page));
        for (&format, by_use) in &mut self.by_last_use {
            by_use.retain(|order, _cell| on_a_kept_page(format, order.page));
        }
    }

    fn new_page_side_within(
        &self,
        format: AtlasFormat,
        width: u32,
        height: u32,
        spare_memory_bytes: Option<u64>,
    ) -> Option<u32> {
        let working_area: u64 = (self.slots.values())
            .filter(|resident| resident.slot.format == format && self.in_the_working_set(resident))
            .map(|resident| resident.room.map(u64::from).iter().product::<u64>())
            .sum::<u64>()
            + u64::from(width) * u64::from(height);
        let smallest = width.max(height);
        let root = working_area.isqrt();
        let side_holding_the_area = root + u64::from(root * root < working_area);
        let holding_the_working_set = u32::try_from(side_holding_the_area)
            .map_or(u32::MAX, u32::next_power_of_two)
            .max(SIDE_HOLDING_MANY_GLYPHS)
            .clamp(smallest, self.largest_page_side);
        let Some(spare_memory_bytes) = spare_memory_bytes else {
            return Some(holding_the_working_set);
        };
        std::iter::successors(Some(holding_the_working_set), |side| Some(side / 2))
            .take_while(|&side| side > smallest)
            .chain([smallest])
            .find(|&side| page_bytes(side, format) <= spare_memory_bytes)
    }

    fn reserved_glyph_page_bytes(&self) -> u64 {
        let glyph_side = SIDE_HOLDING_MANY_GLYPHS.min(self.largest_page_side);
        page_bytes(glyph_side, AtlasFormat::R8)
            .saturating_add(page_bytes(glyph_side, AtlasFormat::Rgba8))
    }

    pub fn resident(&mut self, key: &GlyphMaskKey) -> Option<AtlasSlot> {
        self.resident_mask(&AtlasMaskKey::Glyph(*key))
    }

    pub fn resident_mask(&mut self, key: &AtlasMaskKey) -> Option<AtlasSlot> {
        let drawing = self.frames.drawing();
        let resident = *self.slots.get(key)?;
        if resident.last_used != drawing {
            self.keep_slot_before_change(key.clone());
            let used = ResidentMask {
                last_used: drawing,
                ..resident
            };
            let by_use = self.by_last_use.entry(resident.slot.format).or_default();
            drop(by_use.remove(&resident.use_order()));
            by_use.extend([(
                used.use_order(),
                UsedCell {
                    key: key.clone(),
                    room: used.room,
                },
            )]);
            self.slots.extend([(key.clone(), used)]);
        }
        Some(resident.slot)
    }

    pub fn place(
        &mut self,
        key: GlyphMaskKey,
        mask: &GlyphMask,
    ) -> Result<AtlasPlacement, GlyphAtlasFull> {
        let key = AtlasMaskKey::Glyph(key);
        if let Some(slot) = self.resident_mask(&key) {
            return Ok(AtlasPlacement::Resident(slot));
        }
        let (width, height) = (mask.extent().width(), mask.extent().height());
        if width > self.largest_page_side || height > self.largest_page_side {
            return Ok(AtlasPlacement::LargerThanAPage);
        }
        let format = AtlasFormat::of(mask.pixels());
        self.keep_pages_before_change(format);
        let cell = if let Some(cell) = self.existing_or_idle_cell(format, width, height) {
            cell
        } else {
            let side = self
                .new_page_side_within(format, width, height, self.spare_memory_bytes)
                .ok_or_else(|| {
                    self.full(
                        format,
                        width.max(height),
                        self.spare_memory_bytes.unwrap_or(0),
                    )
                })?;
            self.allocate_new_page(format, side, width, height)
        };
        Ok(AtlasPlacement::Uploaded(
            self.record_placement(key, format, cell, mask),
        ))
    }

    pub fn try_place_optional(
        &mut self,
        key: AtlasMaskKey,
        mask: &GlyphMask,
    ) -> Option<AtlasPlacement> {
        if let Some(slot) = self.resident_mask(&key) {
            return Some(AtlasPlacement::Resident(slot));
        }
        let (width, height) = (mask.extent().width(), mask.extent().height());
        if width > self.largest_page_side || height > self.largest_page_side {
            return None;
        }
        let format = AtlasFormat::of(mask.pixels());
        self.keep_pages_before_change(format);
        let cell = if let Some(cell) = self.existing_or_idle_cell(format, width, height) {
            cell
        } else {
            let budget = match self.spare_memory_bytes {
                Some(spare) => Some(spare.checked_sub(self.reserved_glyph_page_bytes())?),
                None => None,
            };
            let side = self.new_page_side_within(format, width, height, budget)?;
            self.allocate_new_page(format, side, width, height)
        };
        Some(AtlasPlacement::Uploaded(
            self.record_placement(key, format, cell, mask),
        ))
    }

    fn existing_or_idle_cell(
        &mut self,
        format: AtlasFormat,
        width: u32,
        height: u32,
    ) -> Option<Cell> {
        (self.pages.get_mut(&format))
            .and_then(|pages| pages.cell(width, height))
            .or_else(|| self.idle_cell(format, width, height))
    }

    fn allocate_new_page(
        &mut self,
        format: AtlasFormat,
        side: u32,
        width: u32,
        height: u32,
    ) -> Cell {
        if let Some(spare_memory_bytes) = &mut self.spare_memory_bytes {
            *spare_memory_bytes -= page_bytes(side, format);
        }
        self.pages
            .entry(format)
            .or_default()
            .new_page(side, width, height)
    }

    fn record_placement(
        &mut self,
        key: AtlasMaskKey,
        format: AtlasFormat,
        cell: Cell,
        mask: &GlyphMask,
    ) -> AtlasSlot {
        let slot = AtlasSlot {
            format,
            page: cell.page,
            page_side: cell.page_side,
            left: cell.left,
            top: cell.top,
            width: mask.extent().width(),
            height: mask.extent().height(),
            mask_left: mask.left(),
            mask_top: mask.top(),
        };
        let resident = ResidentMask {
            slot,
            room: cell.room,
            last_used: self.frames.drawing(),
        };
        self.by_last_use.entry(format).or_default().extend([(
            resident.use_order(),
            UsedCell {
                key: key.clone(),
                room: cell.room,
            },
        )]);
        self.keep_slot_before_change(key.clone());
        self.slots.extend([(key, resident)]);
        slot
    }

    fn idle_cell(&mut self, format: AtlasFormat, width: u32, height: u32) -> Option<Cell> {
        let frames = self.frames;
        let (order, used_key) = (self.by_last_use.get(&format)?.iter())
            .take_while(|(order, _)| !frames.may_still_read(order.last_used))
            .find(|(_, used)| used.room[0] >= width && used.room[1] >= height)
            .map(|(&order, used)| (order, used.key.clone()))?;
        self.keep_slot_before_change(used_key.clone());
        drop(self.by_last_use.get_mut(&format)?.remove(&order));
        let resident = self.slots.remove(&used_key)?;
        Some(Cell {
            page: resident.slot.page,
            page_side: resident.slot.page_side,
            left: resident.slot.left,
            top: resident.slot.top,
            room: resident.room,
        })
    }

    fn full(
        &self,
        format: AtlasFormat,
        smallest_page_side: u32,
        spare_memory_bytes: u64,
    ) -> GlyphAtlasFull {
        GlyphAtlasFull {
            format,
            pages: self.page_count(format),
            masks_in_frame: (self.slots.values())
                .filter(|resident| resident.last_used == self.frames.drawing())
                .count(),
            page_bytes: page_bytes(smallest_page_side, format),
            spare_memory_bytes,
        }
    }
}

fn page_bytes(side: u32, format: AtlasFormat) -> u64 {
    let side = u64::from(side);
    side.saturating_mul(side)
        .saturating_mul(format.bytes_per_pixel())
}

impl FormatPages {
    fn cell(&mut self, width: u32, height: u32) -> Option<Cell> {
        self.cell_on_a_shelf(width, height)
            .or_else(|| self.cell_on_a_new_shelf(width, height))
    }

    fn shelf_with_room(&self, width: u32, height: u32) -> Option<ShelfRoom> {
        let mut from = ShelfRoom {
            height,
            free_width: width,
            page: 0,
            shelf: 0,
        };
        loop {
            let found = *self.shelves_by_room.range(from..).next()?;
            if found.free_width >= width {
                return Some(found);
            }
            from = ShelfRoom {
                height: found.height,
                ..from
            };
        }
    }

    fn cell_on_a_shelf(&mut self, width: u32, height: u32) -> Option<Cell> {
        let room = self.shelf_with_room(width, height)?;
        let page = self.pages.get_mut(room.page)?.as_mut()?;
        let chosen = page.shelves.get_mut(room.shelf)?;
        let left = chosen.filled;
        chosen.filled += width;
        let _taken = self.shelves_by_room.remove(&room);
        let _absent_before = self.shelves_by_room.insert(ShelfRoom {
            free_width: room.free_width - width,
            ..room
        });
        Some(Cell {
            page: room.page,
            page_side: page.side,
            left,
            top: chosen.top,
            room: [width, chosen.height],
        })
    }

    fn cell_on_a_new_shelf(&mut self, width: u32, height: u32) -> Option<Cell> {
        let from = PageRoom {
            free_height: height,
            page: 0,
        };
        let room = *self.pages_by_room.range(from..).next()?;
        let page = self.pages.get_mut(room.page)?.as_mut()?;
        let top = page.side - room.free_height;
        let _taken = self.pages_by_room.remove(&room);
        let _absent_before = self.pages_by_room.insert(PageRoom {
            free_height: room.free_height - height,
            ..room
        });
        let _absent_before = self.shelves_by_room.insert(ShelfRoom {
            height,
            free_width: page.side - width,
            page: room.page,
            shelf: page.shelves.len(),
        });
        page.shelves.push(Shelf {
            top,
            height,
            filled: width,
        });
        Some(Cell {
            page: room.page,
            page_side: page.side,
            left: 0,
            top,
            room: [width, height],
        })
    }

    fn new_page(&mut self, side: u32, width: u32, height: u32) -> Cell {
        let index = (self.pages.iter().position(Option::is_none)).unwrap_or(self.pages.len());
        if index == self.pages.len() {
            self.pages.push(None);
        }
        self.pages[index] = Some(Page {
            side,
            shelves: vec![Shelf {
                top: 0,
                height,
                filled: width,
            }],
        });
        let _absent_before = self.pages_by_room.insert(PageRoom {
            free_height: side - height,
            page: index,
        });
        let _absent_before = self.shelves_by_room.insert(ShelfRoom {
            height,
            free_width: side - width,
            page: index,
            shelf: 0,
        });
        Cell {
            page: index,
            page_side: side,
            left: 0,
            top: 0,
            room: [width, height],
        }
    }

    fn keep_only(&mut self, kept: impl Fn(usize) -> bool) {
        for (index, page) in self.pages.iter_mut().enumerate() {
            if !kept(index) {
                *page = None;
            }
        }
        while self.pages.last().is_some_and(Option::is_none) {
            let _dropped_page = self.pages.pop();
        }
        let pages = &self.pages;
        let on_a_kept_page = |page: usize| pages.get(page).is_some_and(Option::is_some);
        self.shelves_by_room
            .retain(|room| on_a_kept_page(room.page));
        self.pages_by_room.retain(|room| on_a_kept_page(room.page));
    }
}

#[cfg(test)]
mod tests;

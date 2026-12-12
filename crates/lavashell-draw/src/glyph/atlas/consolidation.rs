// SPDX-License-Identifier: GPL-3.0-only
use super::{AtlasFormat, FormatPages, GlyphAtlas, SIDE_HOLDING_MANY_GLYPHS};

pub(super) fn page_bytes(side: u32, format: AtlasFormat) -> u64 {
    let side = u64::from(side);
    side.saturating_mul(side)
        .saturating_mul(format.bytes_per_pixel())
}

pub(super) fn unclamped_side_for_area(area: u64, smallest: u32, minimum_side: u32) -> Option<u32> {
    let root = area.isqrt();
    let side_holding_the_area = root + u64::from(root * root < area);
    let side = u32::try_from(side_holding_the_area)
        .ok()?
        .checked_next_power_of_two()?
        .max(minimum_side)
        .max(smallest);
    Some(side)
}

fn fits_on_one_page(side: u32, rooms: &[[u32; 2]]) -> bool {
    let Some((&[first_width, first_height], rest)) = rooms.split_first() else {
        return false;
    };
    if first_width > side || first_height > side {
        return false;
    }
    let mut simulated = FormatPages::default();
    let first = simulated.new_page(side, first_width, first_height);
    first.page_side == side
        && rest.iter().all(|&[width, height]| {
            width <= side && height <= side && simulated.cell(width, height).is_some()
        })
}

impl GlyphAtlas {
    pub(super) fn working_set_rooms(
        &self,
        format: AtlasFormat,
    ) -> impl Iterator<Item = [u32; 2]> + '_ {
        self.by_last_use
            .get(&format)
            .into_iter()
            .flat_map(|by_use| {
                by_use
                    .iter()
                    .filter(|(order, _)| self.in_the_working_set_at(order.last_used))
                    .map(|(_, cell)| cell.room)
            })
    }

    pub(super) fn working_set_area(&self, format: AtlasFormat) -> u64 {
        self.working_set_rooms(format)
            .map(|room| room.map(u64::from).iter().product::<u64>())
            .fold(0_u64, u64::saturating_add)
    }

    pub(super) fn consolidate_fragmented_pages(&mut self) {
        let mut remaining_spare = self.spare_memory_bytes;
        for format in AtlasFormat::ALL {
            let Some(target_side) = self.consolidation_target_side(format, remaining_spare) else {
                continue;
            };
            if let Some(spare) = &mut remaining_spare {
                *spare -= page_bytes(target_side, format);
            }
            self.retire_format_for_consolidation(format, target_side);
        }
    }

    fn consolidation_target_side(
        &self,
        format: AtlasFormat,
        remaining_spare: Option<u64>,
    ) -> Option<u32> {
        let pages = self.pages.get(&format)?;
        let mut live_pages = 0_usize;
        let mut min_page_side = u32::MAX;
        for page in pages.pages.iter().flatten() {
            live_pages += 1;
            min_page_side = min_page_side.min(page.side);
        }
        if live_pages <= 1 {
            return None;
        }
        let rooms: Vec<[u32; 2]> = self.working_set_rooms(format).collect();
        if rooms.is_empty() {
            return None;
        }
        let mut working_area = 0_u64;
        let mut max_mask_side = 0_u32;
        for &[width, height] in &rooms {
            working_area = working_area.saturating_add(u64::from(width) * u64::from(height));
            max_mask_side = max_mask_side.max(width.max(height));
        }
        let start_side =
            unclamped_side_for_area(working_area, max_mask_side, SIDE_HOLDING_MANY_GLYPHS)?;
        let min_candidate = match self.consolidated_side.get(&format).copied() {
            Some(previous) => start_side.max(previous.checked_mul(2)?),
            None => start_side,
        };
        let budget = match remaining_spare {
            Some(spare) => Some(self.consolidation_budget(format, spare)?),
            None => None,
        };
        let mut candidate = min_candidate;
        while candidate <= self.largest_page_side {
            if budget.is_some_and(|limit| page_bytes(candidate, format) > limit) {
                return None;
            }
            if fits_on_one_page(candidate, &rooms) {
                return (min_page_side < candidate).then_some(candidate);
            }
            candidate = candidate.checked_mul(2)?;
        }
        None
    }

    fn consolidation_budget(&self, format: AtlasFormat, spare: u64) -> Option<u64> {
        match format {
            AtlasFormat::R8 | AtlasFormat::Rgba8 => Some(spare),
            AtlasFormat::R16F | AtlasFormat::Rgba8Srgb | AtlasFormat::Rgba16F => {
                spare.checked_sub(self.reserved_glyph_page_bytes())
            }
        }
    }

    fn retire_format_for_consolidation(&mut self, format: AtlasFormat, target_side: u32) {
        drop(self.pages.remove(&format));
        drop(self.by_last_use.remove(&format));
        self.slots
            .retain(|_key, resident| resident.slot.format != format);
        self.consolidated_side.extend([(format, target_side)]);
    }
}

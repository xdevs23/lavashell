// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, VulkanDrawError};
use lavashell_draw::{PixelExtent, PixelRange, PixelRect};
use std::num::NonZeroU32;
use std::ops::Range;

#[derive(Debug, Default)]
pub(super) struct DrawnPixels {
    drawn: Vec<(PixelRect, usize)>,
    grid: Option<CellGrid>,
}

#[derive(Debug)]
struct CellGrid {
    extent: PixelExtent,
    levels: Vec<GridLevel>,
    links: Vec<CellLink>,
    indexed: Vec<(PixelRange, usize)>,
    added: usize,
}

#[derive(Debug)]
struct GridLevel {
    cell_side: NonZeroU32,
    columns: usize,
    words_per_row: usize,
    occupied: Vec<u64>,
    heads: Vec<Option<LinkId>>,
}

#[derive(Clone, Copy, Debug)]
struct LinkId(NonZeroU32);

#[derive(Clone, Copy, Debug)]
struct CellLink {
    indexed: usize,
    next: Option<LinkId>,
}

#[derive(Clone, Copy, Debug)]
struct CellAt {
    row: usize,
    column: u32,
}

pub(super) fn common_pixels(one: &PixelRange, other: &PixelRange) -> Option<PixelRange> {
    let common = |one: &Range<u32>, other: &Range<u32>| {
        let common = one.start.max(other.start)..one.end.min(other.end);
        (!common.is_empty()).then_some(common)
    };
    Some(PixelRange {
        columns: common(&one.columns, &other.columns)?,
        rows: common(&one.rows, &other.rows)?,
    })
}

fn share_a_pixel(one: &PixelRange, other: &PixelRange) -> bool {
    common_pixels(one, other).is_some()
}

fn index(value: u32) -> Result<usize, VulkanDrawError> {
    usize::try_from(value).map_err(VulkanDrawError::range(CountedValue::PixelCoordinate))
}

fn longest_side(pixels: &PixelRange) -> u32 {
    let width = pixels.columns.end.saturating_sub(pixels.columns.start);
    let height = pixels.rows.end.saturating_sub(pixels.rows.start);
    width.max(height)
}

fn too_many() -> VulkanDrawError {
    VulkanDrawError::TooLarge {
        value: CountedValue::DrawnPixelCells,
    }
}

pub(super) fn finest_cell_side(
    drawn_in_the_pass: &[PixelRect],
    extent: PixelExtent,
) -> Result<NonZeroU32, VulkanDrawError> {
    let mut sides = Vec::new();
    let mut pixels_drawn = 0_u64;
    for pixels in (drawn_in_the_pass.iter()).filter_map(|rect| rect.pixel_range(extent)) {
        sides.extend(NonZeroU32::new(longest_side(&pixels)));
        pixels_drawn = (u64::try_from(pixels.pixel_count()).ok())
            .and_then(|count| pixels_drawn.checked_add(count))
            .ok_or_else(too_many)?;
    }
    let middle = sides.len() / 2;
    let median_side = if sides.is_empty() {
        NonZeroU32::MIN
    } else {
        *sides.select_nth_unstable(middle).1
    };
    let cells = |side: NonZeroU32| {
        u64::from(extent.width().div_ceil(side.get()))
            * u64::from(extent.height().div_ceil(side.get()))
    };
    let longest = extent.width().max(extent.height());
    std::iter::successors(median_side.checked_next_power_of_two(), |side| {
        side.checked_add(side.get())
    })
    .find(|&side| side.get() >= longest || cells(side) <= pixels_drawn)
    .ok_or_else(too_many)
}

fn level_holding(levels: &[GridLevel], pixels: &PixelRange) -> usize {
    let longest = longest_side(pixels);
    (levels.iter())
        .position(|level| level.cell_side.get() >= longest)
        .unwrap_or(levels.len() - 1)
}

fn bits_below(bit: u32) -> u64 {
    1_u64.checked_shl(bit).map_or(u64::MAX, |above| above - 1)
}

impl LinkId {
    fn of(link: usize) -> Result<Self, VulkanDrawError> {
        (u32::try_from(link).ok())
            .and_then(|link| NonZeroU32::MIN.checked_add(link))
            .map(Self)
            .ok_or_else(too_many)
    }

    fn link(self) -> Result<usize, VulkanDrawError> {
        index(self.0.get() - 1)
    }
}

impl DrawnPixels {
    pub(super) fn add(&mut self, rect: PixelRect, run: usize) {
        self.drawn.push((rect, run));
    }

    pub(super) fn last_run_over(
        &mut self,
        rect: PixelRect,
        extent: PixelExtent,
        finest_cell_side: NonZeroU32,
    ) -> Result<Option<usize>, VulkanDrawError> {
        let Some(pixels) = rect.pixel_range(extent) else {
            return Ok(None);
        };
        let grid = match &mut self.grid {
            Some(grid) if grid.covers(extent, finest_cell_side) => grid,
            unfit => unfit.insert(CellGrid::new(extent, finest_cell_side)?),
        };
        for &(rect, run) in &self.drawn[grid.added..] {
            if let Some(pixels) = rect.pixel_range(extent) {
                grid.insert(pixels, run)?;
            }
        }
        grid.added = self.drawn.len();
        grid.last_run_over(&pixels)
    }

    pub(super) fn clear(&mut self) -> Result<(), VulkanDrawError> {
        self.drawn.clear();
        self.grid.as_mut().map_or(Ok(()), CellGrid::clear)
    }
}

impl CellGrid {
    fn new(extent: PixelExtent, finest_cell_side: NonZeroU32) -> Result<Self, VulkanDrawError> {
        let longest = extent.width().max(extent.height());
        let levels = std::iter::successors(Some(finest_cell_side), |side| {
            (side.get() < longest).then(|| side.checked_add(side.get()))?
        })
        .map(|cell_side| GridLevel::new(extent, cell_side))
        .collect::<Result<_, _>>()?;
        Ok(Self {
            extent,
            levels,
            links: Vec::new(),
            indexed: Vec::new(),
            added: 0,
        })
    }

    fn covers(&self, extent: PixelExtent, finest_cell_side: NonZeroU32) -> bool {
        let finest = self.levels.first().map(|level| level.cell_side);
        self.extent == extent && finest == Some(finest_cell_side)
    }

    fn insert(&mut self, pixels: PixelRange, run: usize) -> Result<(), VulkanDrawError> {
        let holding = level_holding(&self.levels, &pixels);
        let level = &mut self.levels[holding];
        let indexed = self.indexed.len();
        let (rows, columns) = level.cells_of(&pixels)?;
        for row in rows {
            for column in columns.clone() {
                let link = LinkId::of(self.links.len())?;
                let next = level.link_cell(CellAt { row, column }, link)?;
                self.links.push(CellLink { indexed, next });
            }
        }
        self.indexed.push((pixels, run));
        Ok(())
    }

    fn last_run_over(&self, pixels: &PixelRange) -> Result<Option<usize>, VulkanDrawError> {
        let mut last = None;
        for level in &self.levels {
            let (rows, columns) = level.cells_of(pixels)?;
            for row in rows {
                for word_at in columns.start / u64::BITS..columns.end.div_ceil(u64::BITS) {
                    let mut word = level.occupied_within(row, word_at, &columns)?;
                    while word != 0 {
                        let column = word_at * u64::BITS + word.trailing_zeros();
                        let mut link = level.heads[level.cell(CellAt { row, column })?];
                        while let Some(id) = link {
                            let CellLink { indexed, next } = self.links[id.link()?];
                            let (drawn, run) = &self.indexed[indexed];
                            if share_a_pixel(drawn, pixels) {
                                last = last.max(Some(*run));
                            }
                            link = next;
                        }
                        word &= word - 1;
                    }
                }
            }
        }
        Ok(last)
    }

    fn clear(&mut self) -> Result<(), VulkanDrawError> {
        for (pixels, _run_drawing_them) in self.indexed.drain(..) {
            let holding = level_holding(&self.levels, &pixels);
            self.levels[holding].clear_cells_of(&pixels)?;
        }
        self.links.clear();
        self.added = 0;
        Ok(())
    }
}

impl GridLevel {
    fn new(extent: PixelExtent, cell_side: NonZeroU32) -> Result<Self, VulkanDrawError> {
        let side = cell_side.get();
        let columns = extent.width().div_ceil(side);
        let rows = index(extent.height().div_ceil(side))?;
        let words_per_row = index(columns.div_ceil(u64::BITS))?;
        let columns = index(columns)?;
        Ok(Self {
            cell_side,
            columns,
            words_per_row,
            occupied: vec![0; words_per_row.checked_mul(rows).ok_or_else(too_many)?],
            heads: vec![None; columns.checked_mul(rows).ok_or_else(too_many)?],
        })
    }

    fn cells_of(&self, pixels: &PixelRange) -> Result<(Range<usize>, Range<u32>), VulkanDrawError> {
        let side = self.cell_side.get();
        let rows = index(pixels.rows.start / side)?..index(pixels.rows.end.div_ceil(side))?;
        Ok((
            rows,
            pixels.columns.start / side..pixels.columns.end.div_ceil(side),
        ))
    }

    fn word_of(&self, row: usize, word: u32) -> Result<usize, VulkanDrawError> {
        Ok(row * self.words_per_row + index(word)?)
    }

    fn cell(&self, CellAt { row, column }: CellAt) -> Result<usize, VulkanDrawError> {
        Ok(row * self.columns + index(column)?)
    }

    fn link_cell(&mut self, at: CellAt, link: LinkId) -> Result<Option<LinkId>, VulkanDrawError> {
        let (cell, word) = (self.cell(at)?, self.word_of(at.row, at.column / u64::BITS)?);
        let bit = 1_u64 << (at.column % u64::BITS);
        let earlier = (self.occupied[word] & bit != 0)
            .then_some(self.heads[cell])
            .flatten();
        self.occupied[word] |= bit;
        self.heads[cell] = Some(link);
        Ok(earlier)
    }

    fn clear_cells_of(&mut self, pixels: &PixelRange) -> Result<(), VulkanDrawError> {
        let (rows, columns) = self.cells_of(pixels)?;
        let words = columns.start / u64::BITS..columns.end.div_ceil(u64::BITS);
        for row in rows {
            let cleared = self.word_of(row, words.start)?..self.word_of(row, words.end)?;
            self.occupied[cleared].fill(0);
        }
        Ok(())
    }

    fn occupied_within(
        &self,
        row: usize,
        word_at: u32,
        columns: &Range<u32>,
    ) -> Result<u64, VulkanDrawError> {
        let first = word_at * u64::BITS;
        let within =
            bits_below(columns.end - first) & !bits_below(columns.start.saturating_sub(first));
        Ok(self.occupied[self.word_of(row, word_at)?] & within)
    }
}

#[cfg(test)]
mod tests;

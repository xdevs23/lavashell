// SPDX-License-Identifier: GPL-3.0-only
use super::entry_count;
use crate::error::GpuDrawError;
use crate::word_space::{WordSpace, narrow_to_f32, rect_edges};
use lavashell_draw::{FlatSegment, PixelRect};
use lavashell_draw_shaders::records::CountedRecordHeader;
use lavashell_draw_shaders::tiles::TILE_PIXELS;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ops::{Bound, Range};

const GATHER_MARGIN_PIXELS: u32 = 1;
const MIN_PATH_TILE_PIXELS: u32 = 2 * GATHER_MARGIN_PIXELS;

#[derive(Debug, PartialEq)]
pub(super) enum PathTile {
    Winding(i32),
    Edges {
        winding: i32,
        segments: Vec<FlatSegment>,
    },
}

#[derive(Debug, PartialEq)]
pub(super) struct PathTiles {
    pub(super) bounds: PixelRect,
    pub(super) tile_pixels: u32,
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) tiles: Vec<PathTile>,
}

#[derive(Clone, Copy)]
struct Gathered {
    low: f64,
    high: f64,
}

#[derive(Clone, Copy, PartialEq)]
struct Row(f64);

#[derive(Default)]
struct WindingSteps {
    changes: BTreeMap<Row, i32>,
}

pub(super) fn bin_segments_into_tiles(
    segments: &[FlatSegment],
    bounds: PixelRect,
) -> Result<PathTiles, GpuDrawError> {
    let tile_pixels = choose_tile_pixels(bounds, segments.len())?;
    let rows = gather_tile_spans(bounds.min_y(), bounds.max_y(), tile_pixels);
    let columns = gather_tile_spans(bounds.min_x(), bounds.max_x(), tile_pixels);
    let mut bands = vec![Vec::new(); rows.len()];
    for &segment in segments {
        let (low, high) = find_rows_spanned(segment);
        for band in &mut bands[find_tiles_reached(&rows, low, high)] {
            band.push(segment);
        }
    }
    let mut tiles = Vec::with_capacity(rows.len() * columns.len());
    for (band, &rows_of_band) in bands.iter().zip(&rows) {
        tiles.extend(bin_band_into_tiles(band, rows_of_band, &columns)?);
    }
    Ok(PathTiles {
        bounds,
        tile_pixels,
        columns: columns.len(),
        rows: rows.len(),
        tiles,
    })
}

impl PathTiles {
    pub(super) fn push_records(&self, words: &mut WordSpace) -> Result<u32, GpuDrawError> {
        let bounds = narrow_to_f32(rect_edges(self.bounds))?;
        let mut winding_tile_at = BTreeMap::new();
        let mut records = Vec::with_capacity(self.tiles.len());
        for tile in &self.tiles {
            records.push(match tile {
                PathTile::Edges { winding, segments } => {
                    push_tile_record(words, bounds, *winding, segments)?
                }
                PathTile::Winding(winding) => match winding_tile_at.entry(*winding) {
                    Entry::Occupied(shared) => *shared.get(),
                    Entry::Vacant(first) => {
                        *first.insert(push_tile_record(words, bounds, *winding, &[])?)
                    }
                },
            });
        }
        let header = CountedRecordHeader {
            bounds,
            count: [
                entry_count(self.columns)?,
                entry_count(self.rows)?,
                self.tile_pixels,
                0,
            ],
        };
        let at = words.push(&header)?;
        words.extend_record_body(records.into_iter().map(|tile| [tile, 0, 0, 0]));
        Ok(at)
    }
}

fn choose_tile_pixels(bounds: PixelRect, segment_count: usize) -> Result<u32, GpuDrawError> {
    let segments = entry_count(segment_count)?;
    if segments == 0 {
        return Ok(TILE_PIXELS);
    }
    let area_per_segment =
        (bounds.width().max(1.0) * bounds.height().max(1.0)) / f64::from(segments);
    let mut tile_pixels = MIN_PATH_TILE_PIXELS;
    while tile_pixels < TILE_PIXELS {
        let next = tile_pixels * 2;
        if area_per_segment < f64::from(tile_pixels * next) {
            return Ok(tile_pixels);
        }
        tile_pixels = next;
    }
    Ok(TILE_PIXELS)
}

fn push_tile_record(
    words: &mut WordSpace,
    bounds: [f32; 4],
    winding_left_of_segments: i32,
    segments: &[FlatSegment],
) -> Result<u32, GpuDrawError> {
    let header = CountedRecordHeader {
        bounds,
        count: [
            entry_count(segments.len())?,
            winding_left_of_segments.cast_unsigned(),
            0,
            0,
        ],
    };
    let at = words.push(&header)?;
    for segment in segments {
        let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
        words.push_record_body(&narrow_to_f32([x0, y0, x1, y1])?);
    }
    Ok(at)
}

fn gather_tile_spans(low: f64, high: f64, tile_pixels: u32) -> Vec<Gathered> {
    let side = f64::from(tile_pixels);
    let margin = f64::from(GATHER_MARGIN_PIXELS);
    let later = (1_u32..)
        .map(|index| low + f64::from(index) * side)
        .take_while(|&start| start < high);
    std::iter::once(low)
        .chain(later)
        .map(|start| Gathered {
            low: start - margin,
            high: start + side + margin,
        })
        .collect()
}

fn find_tiles_reached(spans: &[Gathered], low: f64, high: f64) -> Range<usize> {
    spans.partition_point(|span| span.high < low)..spans.partition_point(|span| span.low <= high)
}

fn bin_band_into_tiles(
    band: &[FlatSegment],
    rows: Gathered,
    columns: &[Gathered],
) -> Result<Vec<PathTile>, GpuDrawError> {
    let mut kept = vec![Vec::new(); columns.len()];
    let mut left_behind_at = vec![Vec::new(); columns.len() + 1];
    for &segment in band {
        let (low, high) = find_columns_spanned(segment);
        let reached = find_tiles_reached(columns, low, high);
        for tile in &mut kept[reached.clone()] {
            tile.push(segment);
        }
        left_behind_at[reached.end].push(segment);
    }
    let mut before = WindingSteps::default();
    let mut tiles = Vec::with_capacity(columns.len());
    for (column, (mut segments, columns_of_tile)) in kept.into_iter().zip(columns).enumerate() {
        for &segment in &left_behind_at[column] {
            before.add(segment, rows);
        }
        tiles.push(match before.find_winding_throughout(rows) {
            Some(winding) if segments.is_empty() => PathTile::Winding(winding),
            Some(winding) => PathTile::Edges { winding, segments },
            None => {
                segments.extend(before.convert_into_vertical_segments_at(columns_of_tile.low)?);
                PathTile::Edges {
                    winding: 0,
                    segments,
                }
            }
        });
    }
    Ok(tiles)
}

fn find_rows_spanned(segment: FlatSegment) -> (f64, f64) {
    order_ends(segment.start()[1], segment.end()[1])
}

fn find_columns_spanned(segment: FlatSegment) -> (f64, f64) {
    order_ends(segment.start()[0], segment.end()[0])
}

fn order_ends(start: f64, end: f64) -> (f64, f64) {
    (start.min(end), start.max(end))
}

impl Eq for Row {}

impl Ord for Row {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl PartialOrd for Row {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl WindingSteps {
    fn add(&mut self, segment: FlatSegment, rows: Gathered) {
        let (start, end) = (segment.start()[1], segment.end()[1]);
        let winding = match start.total_cmp(&end) {
            Ordering::Less => 1,
            Ordering::Greater => -1,
            Ordering::Equal => return,
        };
        let (low, high) = (start.min(end).max(rows.low), start.max(end).min(rows.high));
        if low < high {
            self.shift_at(low, winding);
            self.shift_at(high, -winding);
        }
    }

    fn find_winding_throughout(&self, rows: Gathered) -> Option<i32> {
        let within = (
            Bound::Excluded(Row(rows.low)),
            Bound::Excluded(Row(rows.high)),
        );
        let steps_within = self.changes.range(within).next().is_some();
        let above = self
            .changes
            .range(..=Row(rows.low))
            .map(|(_, &change)| change);
        (!steps_within).then(|| above.sum())
    }

    fn shift_at(&mut self, at: f64, change: i32) {
        let shifted = self.changes.remove(&Row(at)).unwrap_or(0) + change;
        if shifted != 0 {
            self.changes.extend([(Row(at), shifted)]);
        }
    }

    fn convert_into_vertical_segments_at(&self, x: f64) -> Result<Vec<FlatSegment>, GpuDrawError> {
        let mut segments = Vec::new();
        let mut winding = 0_i32;
        let mut from = f64::NEG_INFINITY;
        for (&Row(at), &change) in &self.changes {
            if winding != 0 {
                let (start, end) = if winding > 0 { (from, at) } else { (at, from) };
                for _ in 0..winding.unsigned_abs() {
                    segments.push(FlatSegment::new([x, start], [x, end])?);
                }
            }
            winding += change;
            from = at;
        }
        Ok(segments)
    }
}

#[cfg(test)]
mod tests;

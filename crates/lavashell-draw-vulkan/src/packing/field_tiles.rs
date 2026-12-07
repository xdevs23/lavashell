// SPDX-License-Identifier: GPL-3.0-only
use super::path_tiles::PATH_TILE_PIXELS;
use lavashell_draw::{PixelRect, ReachBox};

pub(crate) const FIELD_TILE_PIXELS: u32 = PATH_TILE_PIXELS;
pub(crate) const FIELD_TILE_LEVELS: u32 = FIELD_TILE_PIXELS.trailing_zeros();
pub(crate) const BLENDED_MEMBER_COUNT: usize = 2;
const QUADRANTS: usize = 4;

const _: () = assert!(FIELD_TILE_PIXELS.is_power_of_two());

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FieldNode {
    Leaf(Vec<u32>),
    Split(Box<[FieldNode; QUADRANTS]>),
}

#[derive(Debug, PartialEq)]
pub(super) struct FieldTiles {
    pub(super) origin: [f64; 2],
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) tiles: Vec<FieldNode>,
}

#[derive(Clone, Copy)]
struct Cell {
    min: [f64; 2],
    side: f64,
}

#[derive(Clone, Copy)]
struct Candidate {
    member: u32,
    edges: [f64; 4],
}

impl Cell {
    fn is_touched_by(self, [min_x, min_y, max_x, max_y]: [f64; 4]) -> bool {
        let [x, y] = self.min;
        min_x < x + self.side && max_x > x && min_y < y + self.side && max_y > y
    }

    fn is_covered_by(self, [min_x, min_y, max_x, max_y]: [f64; 4]) -> bool {
        let [x, y] = self.min;
        let last = self.side - 1.0;
        min_x < x + 1.0 && max_x > x + last && min_y < y + 1.0 && max_y > y + last
    }

    fn quadrants(self) -> [Self; QUADRANTS] {
        let side = self.side / 2.0;
        let [x, y] = self.min;
        [[0.0, 0.0], [side, 0.0], [0.0, side], [side, side]].map(|[right, down]| Self {
            min: [x + right, y + down],
            side,
        })
    }

    fn node(self, candidates: &[Candidate]) -> FieldNode {
        let touching: Vec<Candidate> = (candidates.iter().copied())
            .filter(|candidate| self.is_touched_by(candidate.edges))
            .collect();
        let covering = (touching.iter())
            .filter(|candidate| self.is_covered_by(candidate.edges))
            .count();
        if touching.len() <= BLENDED_MEMBER_COUNT || covering >= BLENDED_MEMBER_COUNT {
            return FieldNode::Leaf(touching.iter().map(|candidate| candidate.member).collect());
        }
        FieldNode::Split(Box::new(
            self.quadrants().map(|quadrant| quadrant.node(&touching)),
        ))
    }
}

fn tile_starts(low: f64, high: f64) -> Vec<f64> {
    let side = f64::from(FIELD_TILE_PIXELS);
    std::iter::successors(Some(low), |start| Some(start + side))
        .take_while(|&start| start < high)
        .collect()
}

pub(super) fn bin_members_into_tiles(
    reaches: impl IntoIterator<Item = (u32, ReachBox)>,
    queried: Option<PixelRect>,
) -> FieldTiles {
    let Some(covered) = queried.map(PixelRect::covered_pixels) else {
        return FieldTiles {
            origin: [0.0; 2],
            columns: 0,
            rows: 0,
            tiles: Vec::new(),
        };
    };
    let candidates: Vec<Candidate> = (reaches.into_iter())
        .map(|(member, reach)| Candidate {
            member,
            edges: reach.edges().map(f64::from),
        })
        .collect();
    let columns = tile_starts(covered.min_x(), covered.max_x());
    let rows = tile_starts(covered.min_y(), covered.max_y());
    let tiles = (rows.iter())
        .flat_map(|&y| columns.iter().map(move |&x| [x, y]))
        .map(|min| {
            Cell {
                min,
                side: f64::from(FIELD_TILE_PIXELS),
            }
            .node(&candidates)
        })
        .collect();
    FieldTiles {
        origin: [covered.min_x(), covered.min_y()],
        columns: columns.len(),
        rows: rows.len(),
        tiles,
    }
}

#[cfg(test)]
mod tests;

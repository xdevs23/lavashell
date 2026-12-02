// SPDX-License-Identifier: GPL-3.0-only
use super::{Sample, ZeroLevel, middle_of};
use crate::geometry::PixelExtent;
use std::ops::Range;

const LARGEST_BLOCK_SIDE_SAMPLED_AT_EVERY_CORNER: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct GridCell {
    pub(super) row: u32,
    pub(super) column: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum GridEdge {
    Across { row: u32, column: u32 },
    Down { row: u32, column: u32 },
}

pub(super) struct Block {
    pub(super) rows: Range<u32>,
    pub(super) columns: Range<u32>,
}

struct Link {
    leaving: GridEdge,
    entering: GridEdge,
    ends: [Sample; 2],
}

fn halves_of(span: Range<u32>) -> impl Iterator<Item = Range<u32>> {
    let middle = span.start + (span.end - span.start) / 2;
    [span.start..middle, middle..span.end]
        .into_iter()
        .filter(|half| !half.is_empty())
}

impl GridCell {
    const fn walk(self) -> [GridEdge; 4] {
        let Self { row, column } = self;
        [
            GridEdge::Across { row, column },
            GridEdge::Down {
                row,
                column: column + 1,
            },
            GridEdge::Across {
                row: row + 1,
                column,
            },
            GridEdge::Down { row, column },
        ]
    }
}

impl Block {
    fn is_sampled_at_every_corner(&self) -> bool {
        self.rows.len() <= LARGEST_BLOCK_SIDE_SAMPLED_AT_EVERY_CORNER
            && self.columns.len() <= LARGEST_BLOCK_SIDE_SAMPLED_AT_EVERY_CORNER
    }

    fn halves(self) -> Vec<Self> {
        if self.rows.len() > self.columns.len() {
            let columns = self.columns;
            (halves_of(self.rows))
                .map(|rows| Self {
                    rows,
                    columns: columns.clone(),
                })
                .collect()
        } else {
            let rows = self.rows;
            (halves_of(self.columns))
                .map(|columns| Self {
                    rows: rows.clone(),
                    columns,
                })
                .collect()
        }
    }
}

impl ZeroLevel<'_> {
    fn misses_zero_level(&self, block: &Block) -> bool {
        let centre_of =
            |span: &Range<u32>| f64::midpoint(f64::from(span.start), f64::from(span.end));
        let centre = [
            self.origin[0] + centre_of(&block.columns) * self.cell,
            self.origin[1] + centre_of(&block.rows) * self.cell,
        ];
        let lengths = [&block.columns, &block.rows].map(|span| f64::from(span.end - span.start));
        let reach = 0.5 * self.cell * libm::hypot(lengths[0], lengths[1]);
        self.field.distance(centre).abs() > reach + self.resolution
    }

    pub(super) fn blocks_near_zero_level(&self, grid: PixelExtent) -> Vec<Block> {
        let mut near = Vec::new();
        let mut blocks = vec![Block {
            rows: 0..grid.height(),
            columns: 0..grid.width(),
        }];
        while let Some(block) = blocks.pop() {
            if self.misses_zero_level(&block) {
                continue;
            }
            if block.is_sampled_at_every_corner() {
                near.push(block);
            } else {
                blocks.extend(block.halves());
            }
        }
        near
    }

    fn links_in_cell(&self, cell: GridCell, corners: [Sample; 4]) -> Vec<Link> {
        let inside = corners.map(Sample::is_inside);
        let crossings: Vec<(GridEdge, [Sample; 2], bool)> = (cell.walk().into_iter().enumerate())
            .filter(|&(from, _)| inside[from] != inside[(from + 1) % 4])
            .map(|(from, edge)| {
                let to = (from + 1) % 4;
                (edge, [corners[from], corners[to]], inside[to])
            })
            .collect();
        let count = crossings.len();
        let centre_inside =
            count == 4 && self.is_inside(middle_of(corners[0].point, corners[2].point));
        (crossings.iter().enumerate())
            .filter(|&(_, &(_, _, entering))| !entering)
            .map(|(index, &(leaving, ends, _))| {
                let partner = if centre_inside {
                    (index + 1) % count
                } else {
                    (index + count - 1) % count
                };
                Link {
                    leaving,
                    entering: crossings[partner].0,
                    ends,
                }
            })
            .collect()
    }

    fn links_in_block(&self, block: &Block) -> Vec<Link> {
        let corners: Vec<Vec<Sample>> = (block.rows.start..=block.rows.end)
            .map(|row| {
                (block.columns.start..=block.columns.end)
                    .map(|column| self.sample(self.grid_point(column, row)))
                    .collect()
            })
            .collect();
        (block.rows.clone().zip(corners.windows(2)))
            .flat_map(|(row, pair)| {
                let (top, bottom) = (pair[0].windows(2), pair[1].windows(2));
                (block.columns.clone().zip(top.zip(bottom))).flat_map(
                    move |(column, (top, bottom))| {
                        let corners = [top[0], top[1], bottom[1], bottom[0]];
                        self.links_in_cell(GridCell { row, column }, corners)
                    },
                )
            })
            .collect()
    }

    pub(super) fn crossings(&self, grid: PixelExtent) -> (Vec<[f64; 2]>, Vec<usize>) {
        let mut links: Vec<Link> = (self.blocks_near_zero_level(grid).iter())
            .flat_map(|block| self.links_in_block(block))
            .collect();
        links.sort_unstable_by_key(|link| link.leaving);
        let vertices = (links.iter())
            .map(|link| self.crossing_between(link.ends[0], link.ends[1]))
            .collect();
        let mut by_target: Vec<usize> = (0..links.len()).collect();
        by_target.sort_unstable_by_key(|&index| links[index].entering);
        let mut next = vec![0; links.len()];
        for (target, source) in by_target.into_iter().enumerate() {
            next[source] = target;
        }
        (vertices, next)
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use super::path_tiles::{PathTile, PathTiles, bin_segments_into_tiles};
use super::{Packing, entry_count};
use crate::records::{
    CountedRecordHeader, OutlinePieceRecord, PlacementRecord, Words, floats, rect_edges,
};
use crate::shader_codes::{ClipOutlineKind, ShaderCode};
use lavashell_draw::{
    ClipOutline, ClipStack, ConvexOutline, DrawError, FlatSegment, OutlineEdge, PathShape,
    Placement, ShapeId,
};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

const THE_WHOLE_PLANE: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];

impl Packing<'_> {
    pub(super) fn outline(&mut self, id: ShapeId) -> Result<u32, DrawError> {
        if let Some(at) = self.range().outline_at.get(&id) {
            return Ok(*at);
        }
        let shape = self.shape(id);
        let outline = ConvexOutline::of(&shape);
        let bands = (shape.inscribed_bands()?.into_iter().flatten())
            .map(|band| floats(rect_edges(band)))
            .collect::<Result<Vec<_>, DrawError>>()?;
        let pieces = (outline.pieces().iter())
            .map(|piece| {
                let (low, high) = piece.rows();
                let (side, x, tail) = match piece.edge() {
                    OutlineEdge::Line(line) => {
                        let (x, y) = line.point();
                        (0.0, x, [y, line.dx_dy(), 0.0, 0.0])
                    }
                    OutlineEdge::Ellipse(branch) => {
                        let (center_x, center_y) = branch.center();
                        (
                            branch.side().sign(),
                            center_x,
                            [center_y, branch.slope(), branch.width(), branch.reach()],
                        )
                    }
                };
                Ok(OutlinePieceRecord {
                    rows_side_x: floats([low, high, side, x])?,
                    tail: floats(tail)?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let header = CountedRecordHeader {
            bounds: floats(rect_edges(outline.bounds()))?,
            count: [entry_count(pieces.len())?, entry_count(bands.len())?, 0, 0],
        };
        let at = self.range().words.push(&header)?;
        for piece in &pieces {
            let _after_the_header: u32 = self.range().words.push(piece)?;
        }
        for band in &bands {
            let _after_the_pieces: u32 = self.range().words.push(band)?;
        }
        let _first_outline_of_shape = self.range().outline_at.insert(id, at);
        Ok(at)
    }

    pub(super) fn clip(
        &mut self,
        clip: Option<ClipStack>,
    ) -> Result<([u32; 4], [f32; 4]), DrawError> {
        let Some(clip) = clip else {
            return Ok(([0; 4], [0.0; 4]));
        };
        let [at, outlines_at] = if let Some(lists) = self.range().clips_at.get(&clip) {
            *lists
        } else {
            let lists = [self.rounded_clips(clip)?, self.outline_clips(clip)?];
            let _first_lists_of_clip = self.range().clips_at.insert(clip, lists);
            lists
        };
        let bounds = match clip.bounds() {
            Some(bounds) => floats(rect_edges(bounds))?,
            None => THE_WHOLE_PLANE,
        };
        Ok((
            [at, entry_count(clip.shape_ids().len())?, 1, outlines_at],
            bounds,
        ))
    }

    pub(super) fn placement(&mut self, placement: Placement) -> Result<[u32; 4], DrawError> {
        if let Some(at) = self.range().placement_at.get(&placement) {
            return Ok([*at, 0, 0, 0]);
        }
        let at = if let Some(at) = self.range().header_record(placement)? {
            at
        } else {
            let record = self.placement_record(placement)?;
            self.range().words.push(&record)?
        };
        let _first_record_of_placement = self.range().placement_at.insert(placement, at);
        Ok([at, 0, 0, 0])
    }

    pub(super) fn placement_record(
        &mut self,
        placement: Placement,
    ) -> Result<PlacementRecord, DrawError> {
        let (clips, clip_bounds) = self.clip(placement.clip())?;
        let [x, y] = placement.offset();
        Ok(PlacementRecord {
            offset: [x, y, 0, 0],
            clips,
            clip_bounds,
        })
    }

    fn rounded_clips(&mut self, clip: ClipStack) -> Result<u32, DrawError> {
        let outlines = (clip.shape_ids())
            .map(|id| self.outline(id))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((self.range().words).extend(outlines.into_iter().map(|outline| [outline, 0, 0, 0]))?)
    }

    fn outline_clips(&mut self, clip: ClipStack) -> Result<u32, DrawError> {
        let clips = self.clips_of(clip);
        let entries = (clips.iter())
            .map(|clip| {
                let side = clip.side().code();
                Ok(match clip.outline() {
                    ClipOutline::RoundedRect(id) => [
                        ClipOutlineKind::RoundedRect.code(),
                        self.outline(*id)?,
                        side,
                        0,
                    ],
                    ClipOutline::Path(path) => [
                        ClipOutlineKind::Path.code(),
                        self.path(path)?,
                        side,
                        path.rule().code(),
                    ],
                })
            })
            .collect::<Result<Vec<Words>, DrawError>>()?;
        let header = [entry_count(entries.len())?, 0, 0, 0];
        Ok(self
            .range()
            .words
            .extend(std::iter::once(header).chain(entries))?)
    }

    pub(super) fn path(&mut self, path: &PathShape) -> Result<u32, DrawError> {
        let bounds = floats(rect_edges(path.bounds()))?;
        let PathTiles {
            columns,
            rows,
            tiles,
        } = bin_segments_into_tiles(path.segments(), path.bounds())?;
        let mut winding_tile_at = BTreeMap::new();
        let mut records = Vec::with_capacity(tiles.len());
        for tile in &tiles {
            records.push(match tile {
                PathTile::Edges { winding, segments } => {
                    self.push_path_tile(bounds, *winding, segments)?
                }
                PathTile::Winding(winding) => match winding_tile_at.entry(*winding) {
                    Entry::Occupied(shared) => *shared.get(),
                    Entry::Vacant(first) => {
                        *first.insert(self.push_path_tile(bounds, *winding, &[])?)
                    }
                },
            });
        }
        let header = CountedRecordHeader {
            bounds,
            count: [entry_count(columns)?, entry_count(rows)?, 0, 0],
        };
        let at = self.range().words.push(&header)?;
        let _tiles_after_the_header: u32 =
            (self.range().words).extend(records.into_iter().map(|tile| [tile, 0, 0, 0]))?;
        Ok(at)
    }

    fn push_path_tile(
        &mut self,
        bounds: [f32; 4],
        winding_left_of_segments: i32,
        segments: &[FlatSegment],
    ) -> Result<u32, DrawError> {
        let header = CountedRecordHeader {
            bounds,
            count: [
                entry_count(segments.len())?,
                winding_left_of_segments.cast_unsigned(),
                0,
                0,
            ],
        };
        let at = self.range().words.push(&header)?;
        for segment in segments {
            let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
            let _after_the_header: u32 = self.range().words.push(&floats([x0, y0, x1, y1])?)?;
        }
        Ok(at)
    }
}

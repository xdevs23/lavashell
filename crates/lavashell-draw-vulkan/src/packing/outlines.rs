// SPDX-License-Identifier: GPL-3.0-only
use super::needs::PieceNeeds;
use super::path_tiles::{PathTile, PathTiles, bin_segments_into_tiles};
use super::{Packing, entry_count};
use crate::records::{
    CountedRecordHeader, OutlinePieceRecord, PlacementRecord, Words, floats, rect_edges,
};
use crate::shader_codes::{ClipOutlineKind, ShaderCode, ShapeKind};
use crate::shader_groups::ShaderFeature;
use lavashell_draw::{
    ClipOutline, ClipSide, ClipStack, ConvexOutline, DrawError, FlatSegment, OutlineEdge,
    OutlinePiece, PathShape, PixelRect, Placement, RoundedRectShape, ShapeId,
};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

const THE_WHOLE_PLANE: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PackedOutline {
    pub(super) at: u32,
    fill: OutlineFill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutlineFill {
    Sharp,
    Rounded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ClipLists {
    at: [u32; 2],
    needs: PieceNeeds,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PackedClip {
    pub(super) words: [u32; 4],
    pub(super) bounds: [f32; 4],
    pub(super) needs: PieceNeeds,
}

struct OutlineRecords {
    header: CountedRecordHeader,
    pieces: Vec<OutlinePieceRecord>,
    bands: Vec<[f32; 4]>,
}

impl PackedOutline {
    pub(super) fn filled(self) -> Words {
        let shape = match self.fill {
            OutlineFill::Sharp => ShapeKind::Rect,
            OutlineFill::Rounded => ShapeKind::RoundedRect,
        };
        [shape.code(), self.at, 0, 0]
    }

    pub(super) fn fill_needs(self) -> PieceNeeds {
        match self.fill {
            OutlineFill::Sharp => PieceNeeds::default(),
            OutlineFill::Rounded => PieceNeeds::regions(ShaderFeature::Edges, 1),
        }
    }
}

fn piece_record(piece: &OutlinePiece) -> Result<OutlinePieceRecord, DrawError> {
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
}

impl OutlineRecords {
    fn of(shape: &RoundedRectShape) -> Result<Self, DrawError> {
        let outline = ConvexOutline::of(shape);
        let bands = (shape.inscribed_bands()?.into_iter().flatten())
            .map(|band| floats(rect_edges(band)))
            .collect::<Result<Vec<_>, DrawError>>()?;
        let pieces = (outline.pieces().iter())
            .map(piece_record)
            .collect::<Result<Vec<_>, DrawError>>()?;
        let header = CountedRecordHeader {
            bounds: floats(rect_edges(outline.bounds()))?,
            count: [entry_count(pieces.len())?, entry_count(bands.len())?, 0, 0],
        };
        Ok(Self {
            header,
            pieces,
            bands,
        })
    }

    fn fill(&self) -> OutlineFill {
        let bounds = self.header.bounds.map(f32::to_bits);
        match self.bands.as_slice() {
            [band] if band.map(f32::to_bits) == bounds => OutlineFill::Sharp,
            _ => OutlineFill::Rounded,
        }
    }
}

impl Packing<'_> {
    pub(super) fn outline(&mut self, id: ShapeId) -> Result<PackedOutline, DrawError> {
        if let Some(packed) = self.range().outline_at.get(&id) {
            return Ok(*packed);
        }
        let records = OutlineRecords::of(&self.shape(id))?;
        let at = self.range().words.push(&records.header)?;
        for piece in &records.pieces {
            let _after_the_header: u32 = self.range().words.push(piece)?;
        }
        for band in &records.bands {
            let _after_the_pieces: u32 = self.range().words.push(band)?;
        }
        let packed = PackedOutline {
            at,
            fill: records.fill(),
        };
        let _first_outline_of_shape = self.range().outline_at.insert(id, packed);
        Ok(packed)
    }

    pub(super) fn rings(&mut self, ids: &[ShapeId]) -> Result<u32, DrawError> {
        if let [ring] = ids {
            return Ok(self.outline(*ring)?.at);
        }
        let outlines: Vec<ConvexOutline> = (ids.iter())
            .map(|id| ConvexOutline::of(&self.shape(*id)))
            .collect();
        let bounds = (outlines.iter())
            .map(ConvexOutline::bounds)
            .reduce(PixelRect::union)
            .map_or(Ok([0.0; 4]), |bounds| floats(rect_edges(bounds)))?;
        let pieces = (outlines.iter())
            .flat_map(|outline| outline.pieces().iter())
            .map(piece_record)
            .collect::<Result<Vec<_>, DrawError>>()?;
        let header = CountedRecordHeader {
            bounds,
            count: [entry_count(pieces.len())?, 0, 0, 0],
        };
        let at = self.range().words.push(&header)?;
        for piece in &pieces {
            let _after_the_header: u32 = self.range().words.push(piece)?;
        }
        Ok(at)
    }

    pub(super) fn clip(&mut self, clip: Option<ClipStack>) -> Result<PackedClip, DrawError> {
        let Some(clip) = clip else {
            return Ok(PackedClip::default());
        };
        let lists = if let Some(lists) = self.range().clips_at.get(&clip) {
            *lists
        } else {
            let (rounded_at, rounded) = self.rounded_clips(clip)?;
            let (outlines_at, outlines) = self.outline_clips(clip)?;
            let lists = ClipLists {
                at: [rounded_at, outlines_at],
                needs: rounded.and(outlines).clipped(),
            };
            let _first_lists_of_clip = self.range().clips_at.insert(clip, lists);
            lists
        };
        let bounds = match clip.bounds() {
            Some(bounds) => floats(rect_edges(bounds))?,
            None => THE_WHOLE_PLANE,
        };
        let [at, outlines_at] = lists.at;
        Ok(PackedClip {
            words: [at, entry_count(clip.shape_ids().len())?, 1, outlines_at],
            bounds,
            needs: lists.needs,
        })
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
        let clip = self.clip(placement.clip())?;
        let [x, y] = placement.offset();
        Ok(PlacementRecord {
            offset: [x, y, 0, 0],
            clips: clip.words,
            clip_bounds: clip.bounds,
        })
    }

    fn rounded_clips(&mut self, clip: ClipStack) -> Result<(u32, PieceNeeds), DrawError> {
        let outlines = (clip.shape_ids())
            .map(|id| Ok(self.outline(id)?.at))
            .collect::<Result<Vec<_>, DrawError>>()?;
        let needs = PieceNeeds::regions(ShaderFeature::Edges, entry_count(outlines.len())?);
        let at =
            (self.range().words).extend(outlines.into_iter().map(|outline| [outline, 0, 0, 0]))?;
        Ok((at, needs))
    }

    fn outline_clips(&mut self, clip: ClipStack) -> Result<(u32, PieceNeeds), DrawError> {
        let clips = self.clips_of(clip);
        let mut needs = PieceNeeds::default();
        let entries = (clips.iter())
            .map(|clip| {
                let side = clip.side().code();
                Ok(match clip.outline() {
                    ClipOutline::RoundedRect(id) => {
                        needs = needs.and(PieceNeeds::regions(ShaderFeature::Edges, 1));
                        [
                            ClipOutlineKind::RoundedRect.code(),
                            self.outline(*id)?.at,
                            side,
                            0,
                        ]
                    }
                    ClipOutline::Path(path) => {
                        needs = needs.and(PieceNeeds::regions(ShaderFeature::Paths, 1));
                        [
                            ClipOutlineKind::Path.code(),
                            self.path(path)?,
                            side,
                            path.rule().code(),
                        ]
                    }
                    ClipOutline::Field(field) => {
                        let queried = match clip.side() {
                            ClipSide::Inside => field.bounds(),
                            ClipSide::Outside => field.reached(),
                        };
                        let packed = self.field(field, queried)?;
                        needs = needs.and(packed.needs);
                        [ClipOutlineKind::Field.code(), packed.at, side, 0]
                    }
                })
            })
            .collect::<Result<Vec<Words>, DrawError>>()?;
        let header = [entry_count(entries.len())?, 0, 0, 0];
        let at = (self.range().words).extend(std::iter::once(header).chain(entries))?;
        Ok((at, needs))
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

#[cfg(test)]
mod tests;

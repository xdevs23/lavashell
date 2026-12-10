// SPDX-License-Identifier: GPL-3.0-only
use super::needs::PieceNeeds;
use super::{Packing, entry_count};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    ClipOutline, ClipSide, ClipStack, ConvexOutline, DrawError, OutlineEdge, OutlinePiece,
    PathShape, PixelRect, Placement, RoundedRectShape, ShapeId,
};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::{
    CountedRecordHeader, OutlinePieceRecord, PlacementRecord, Words,
};
use lavashell_draw_shaders::shader_codes::{ClipOutlineKind, ShaderCode, ShapeKind};

const THE_WHOLE_PLANE: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PackedOutline {
    pub(super) at: u32,
    fill: OutlineFill,
    pub(super) hole: Option<PixelRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutlineFill {
    Sharp,
    Rounded,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClipLists {
    at: [u32; 2],
    needs: PieceNeeds,
    cutout_holes: Vec<PixelRect>,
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

fn piece_record(piece: &OutlinePiece) -> Result<OutlinePieceRecord, GpuDrawError> {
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
        rows_side_x: narrow_to_f32([low, high, side, x])?,
        tail: narrow_to_f32(tail)?,
    })
}

impl OutlineRecords {
    fn of(shape: &RoundedRectShape) -> Result<Self, GpuDrawError> {
        let outline = ConvexOutline::of(shape);
        let bands = (shape.inscribed_bands()?.into_iter().flatten())
            .map(|band| narrow_to_f32(rect_edges(band)))
            .collect::<Result<Vec<_>, DrawError>>()?;
        let pieces = (outline.pieces().iter())
            .map(piece_record)
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        let header = CountedRecordHeader {
            bounds: narrow_to_f32(rect_edges(outline.bounds()))?,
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

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn outline(&mut self, id: ShapeId) -> Result<PackedOutline, GpuDrawError> {
        if let Some(packed) = self.range().outline_at.get(&id) {
            return Ok(*packed);
        }
        let shape = self.shape(id);
        let records = OutlineRecords::of(&shape)?;
        let at = self.range().words.push(&records.header)?;
        for piece in &records.pieces {
            self.range().words.append_record(piece)?;
        }
        for band in &records.bands {
            self.range().words.append_record(band)?;
        }
        let packed = PackedOutline {
            at,
            fill: records.fill(),
            hole: super::geometry::covered_hole(&shape),
        };
        self.range().outline_at.extend([(id, packed)]);
        Ok(packed)
    }

    pub(super) fn rings(&mut self, ids: &[ShapeId]) -> Result<u32, GpuDrawError> {
        if let [ring] = ids {
            return Ok(self.outline(*ring)?.at);
        }
        let outlines: Vec<ConvexOutline> = (ids.iter())
            .map(|id| ConvexOutline::of(&self.shape(*id)))
            .collect();
        let bounds = (outlines.iter())
            .map(ConvexOutline::bounds)
            .reduce(PixelRect::union)
            .map_or(Ok([0.0; 4]), |bounds| narrow_to_f32(rect_edges(bounds)))?;
        let pieces = (outlines.iter())
            .flat_map(|outline| outline.pieces().iter())
            .map(piece_record)
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        let header = CountedRecordHeader {
            bounds,
            count: [entry_count(pieces.len())?, 0, 0, 0],
        };
        let at = self.range().words.push(&header)?;
        for piece in &pieces {
            self.range().words.append_record(piece)?;
        }
        Ok(at)
    }

    pub(super) fn clip(&mut self, clip: Option<ClipStack>) -> Result<PackedClip, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(PackedClip::default());
        };
        let (at, needs) = if let Some(lists) = self.range().clips_at.get(&clip) {
            (lists.at, lists.needs)
        } else {
            let (rounded_at, rounded) = self.rounded_clips(clip)?;
            let (outlines_at, outlines, cutout_holes) = self.outline_clips(clip)?;
            let lists = ClipLists {
                at: [rounded_at, outlines_at],
                needs: rounded.and(outlines).clipped(),
                cutout_holes,
            };
            let packed = (lists.at, lists.needs);
            self.range().clips_at.extend([(clip, lists)]);
            packed
        };
        let bounds = match clip.bounds() {
            Some(bounds) => narrow_to_f32(rect_edges(bounds))?,
            None => THE_WHOLE_PLANE,
        };
        let [at, outlines_at] = at;
        Ok(PackedClip {
            words: [at, entry_count(clip.shape_ids().len())?, 1, outlines_at],
            bounds,
            needs,
        })
    }

    pub(super) fn clip_cutout_holes(&self, clip: Option<ClipStack>) -> &[PixelRect] {
        clip.and_then(|clip| self.range_ref().clips_at.get(&clip))
            .map_or(&[], |lists| lists.cutout_holes.as_slice())
    }

    pub(super) fn placement(&mut self, placement: Placement) -> Result<[u32; 4], GpuDrawError> {
        if let Some(at) = self.range().placement_at.get(&placement) {
            return Ok([*at, 0, 0, 0]);
        }
        let at = if let Some(at) = self.range().header_record(placement)? {
            at
        } else {
            let record = self.placement_record(placement)?;
            self.range().words.push(&record)?
        };
        self.range().placement_at.extend([(placement, at)]);
        Ok([at, 0, 0, 0])
    }

    pub(super) fn placement_record(
        &mut self,
        placement: Placement,
    ) -> Result<PlacementRecord, GpuDrawError> {
        let clip = self.clip(placement.clip())?;
        let [x, y] = placement.offset();
        Ok(PlacementRecord {
            offset: [x, y, 0, 0],
            clips: clip.words,
            clip_bounds: clip.bounds,
        })
    }

    fn rounded_clips(&mut self, clip: ClipStack) -> Result<(u32, PieceNeeds), GpuDrawError> {
        let outlines = (clip.shape_ids())
            .map(|id| Ok(self.outline(id)?.at))
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        let needs = PieceNeeds::regions(ShaderFeature::Edges, entry_count(outlines.len())?);
        let at =
            (self.range().words).extend(outlines.into_iter().map(|outline| [outline, 0, 0, 0]))?;
        Ok((at, needs))
    }

    fn outline_clips(
        &mut self,
        clip: ClipStack,
    ) -> Result<(u32, PieceNeeds, Vec<PixelRect>), GpuDrawError> {
        let clips = self.clips_of(clip);
        let mut needs = PieceNeeds::default();
        let mut cutout_holes = Vec::new();
        let entries = (clips.iter())
            .map(|clip| {
                let side = clip.side().code();
                Ok(match clip.outline() {
                    ClipOutline::RoundedRect(id) => {
                        needs = needs.and(PieceNeeds::regions(ShaderFeature::Edges, 1));
                        let outline = self.outline(*id)?;
                        if clip.side() == ClipSide::Outside
                            && let Some(hole) = outline.hole
                        {
                            cutout_holes.push(hole);
                        }
                        [ClipOutlineKind::RoundedRect.code(), outline.at, side, 0]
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
            .collect::<Result<Vec<Words>, GpuDrawError>>()?;
        let header = [entry_count(entries.len())?, 0, 0, 0];
        let at = (self.range().words).extend(std::iter::once(header).chain(entries))?;
        Ok((at, needs, cutout_holes))
    }

    pub(super) fn path(&mut self, path: &PathShape) -> Result<u32, GpuDrawError> {
        let tiles = self.path_tiles.tiles_of(path)?;
        tiles.push_records(&mut self.range().words)
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::rect_area;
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
    inscribed_bands: [Option<PixelRect>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutlineFill {
    Sharp,
    Rounded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RoundedClip {
    outline_at: u32,
    bands: [Option<PixelRect>; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClipLists {
    at: [u32; 2],
    needs: PieceNeeds,
    outline_needs: PieceNeeds,
    rounded: Vec<RoundedClip>,
    cutout_holes: Vec<PixelRect>,
}

enum FilteredRoundedClips {
    None {
        outlines_at: u32,
        outline_needs: PieceNeeds,
    },
    All {
        at: [u32; 2],
        count: usize,
        needs: PieceNeeds,
    },
    Subset {
        outlines: Vec<u32>,
        outlines_at: u32,
        outline_needs: PieceNeeds,
    },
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
    inscribed_bands: [Option<PixelRect>; 2],
}

impl PackedOutline {
    pub(super) fn filled(self) -> Words {
        let shape = match self.fill {
            OutlineFill::Sharp => ShapeKind::Rect,
            OutlineFill::Rounded => ShapeKind::RoundedRect,
        };
        [shape.code(), self.at, 0, 0]
    }

    pub(super) fn rect_shape_words(self) -> Words {
        [ShapeKind::Rect.code(), self.at, 0, 0]
    }

    pub(super) fn is_rounded(self) -> bool {
        self.fill == OutlineFill::Rounded
    }

    pub(super) fn fill_needs(self) -> PieceNeeds {
        match self.fill {
            OutlineFill::Sharp => PieceNeeds::default(),
            OutlineFill::Rounded => PieceNeeds::regions(ShaderFeature::Edges, 1),
        }
    }

    pub(super) fn interior_pixels(self, within: PixelRect) -> Result<Option<PixelRect>, DrawError> {
        let [first, second] = self.inscribed_bands;
        let candidates = [
            first.map(inner_pixels).transpose()?.flatten(),
            second.map(inner_pixels).transpose()?.flatten(),
            self.hole,
        ];
        Ok(candidates
            .into_iter()
            .flatten()
            .filter_map(|rect| rect.intersect(within))
            .max_by(|a, b| rect_area(*a).total_cmp(&rect_area(*b))))
    }
}

fn inner_pixels(rect: PixelRect) -> Result<Option<PixelRect>, DrawError> {
    let min_x = rect.min_x().ceil();
    let min_y = rect.min_y().ceil();
    let max_x = rect.max_x().floor();
    let max_y = rect.max_y().floor();
    (min_x < max_x && min_y < max_y)
        .then(|| PixelRect::from_edges(min_x, min_y, max_x, max_y))
        .transpose()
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
        let inscribed_bands = shape.inscribed_bands()?;
        let bands = (inscribed_bands.into_iter().flatten())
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
            inscribed_bands,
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

pub(super) fn encloses(outer: PixelRect, inner: PixelRect) -> bool {
    outer.min_x() <= inner.min_x()
        && outer.min_y() <= inner.min_y()
        && inner.max_x() <= outer.max_x()
        && inner.max_y() <= outer.max_y()
}

pub(super) fn encloses_any(bands: [Option<PixelRect>; 2], rect: PixelRect) -> bool {
    bands.into_iter().flatten().any(|band| encloses(band, rect))
}

fn clip_bounds(clip: ClipStack) -> Result<[f32; 4], DrawError> {
    match clip.bounds() {
        Some(bounds) => narrow_to_f32(rect_edges(bounds)),
        None => Ok(THE_WHOLE_PLANE),
    }
}

fn effective_clip_quad(clip: ClipStack, quad: PixelRect) -> PixelRect {
    clip.bounds()
        .and_then(|bounds| quad.intersect(bounds))
        .unwrap_or(quad)
}

fn edge_free_clip(
    clip: ClipStack,
    quad: PixelRect,
    outlines_at: u32,
    outline_needs: PieceNeeds,
) -> Result<PackedClip, DrawError> {
    if outline_needs == PieceNeeds::default()
        && clip.bounds().is_none_or(|bounds| encloses(bounds, quad))
    {
        return Ok(PackedClip::default());
    }
    Ok(PackedClip {
        words: [0, 0, 1, outlines_at],
        bounds: clip_bounds(clip)?,
        needs: outline_needs.clipped(),
    })
}

impl ClipLists {
    fn has_edge_clips(&self, effective: PixelRect) -> bool {
        self.outline_needs != PieceNeeds::default()
            || (self.rounded.iter()).any(|entry| !encloses_any(entry.bands, effective))
    }

    fn filter_for(&self, effective: PixelRect) -> FilteredRoundedClips {
        let [all_rounded_at, outlines_at] = self.at;
        let total = self.rounded.len();
        let kept_count = (self.rounded.iter())
            .filter(|entry| !encloses_any(entry.bands, effective))
            .count();
        if kept_count == 0 {
            FilteredRoundedClips::None {
                outlines_at,
                outline_needs: self.outline_needs,
            }
        } else if kept_count == total {
            FilteredRoundedClips::All {
                at: [all_rounded_at, outlines_at],
                count: total,
                needs: self.needs,
            }
        } else {
            let outlines = (self.rounded.iter())
                .filter(|entry| !encloses_any(entry.bands, effective))
                .map(|entry| entry.outline_at)
                .collect();
            FilteredRoundedClips::Subset {
                outlines,
                outlines_at,
                outline_needs: self.outline_needs,
            }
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
            inscribed_bands: records.inscribed_bands,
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
        let (at, count, needs) = if let Some(lists) = self.range_ref().clips_at.get(&clip) {
            (lists.at, lists.rounded.len(), lists.needs)
        } else {
            let lists = self.build_clip_lists(clip)?;
            let packed = (lists.at, lists.rounded.len(), lists.needs);
            self.range().clips_at.extend([(clip, lists)]);
            packed
        };
        let [rounded_at, outlines_at] = at;
        Ok(PackedClip {
            words: [rounded_at, entry_count(count)?, 1, outlines_at],
            bounds: clip_bounds(clip)?,
            needs,
        })
    }

    pub(super) fn clip_if_edge_free(
        &self,
        clip: Option<ClipStack>,
        quad: PixelRect,
    ) -> Result<Option<PackedClip>, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(Some(PackedClip::default()));
        };
        let Some(lists) = self.range_ref().clips_at.get(&clip) else {
            return Ok(None);
        };
        if lists.has_edge_clips(effective_clip_quad(clip, quad)) {
            return Ok(None);
        }
        Ok(Some(edge_free_clip(
            clip,
            quad,
            lists.at[1],
            PieceNeeds::default(),
        )?))
    }

    pub(super) fn clip_within(
        &mut self,
        clip: Option<ClipStack>,
        quad: PixelRect,
    ) -> Result<PackedClip, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(PackedClip::default());
        };
        let effective = effective_clip_quad(clip, quad);
        let filtered = if let Some(lists) = self.range_ref().clips_at.get(&clip) {
            lists.filter_for(effective)
        } else {
            let lists = self.build_clip_lists(clip)?;
            let filtered = lists.filter_for(effective);
            self.range().clips_at.extend([(clip, lists)]);
            filtered
        };
        match filtered {
            FilteredRoundedClips::None {
                outlines_at,
                outline_needs,
            } => Ok(edge_free_clip(clip, quad, outlines_at, outline_needs)?),
            FilteredRoundedClips::All {
                at: [rounded_at, outlines_at],
                count,
                needs,
            } => Ok(PackedClip {
                words: [rounded_at, entry_count(count)?, 1, outlines_at],
                bounds: clip_bounds(clip)?,
                needs,
            }),
            FilteredRoundedClips::Subset {
                outlines,
                outlines_at,
                outline_needs,
            } => {
                let count = entry_count(outlines.len())?;
                let rounded_at = self.filtered_rounded_clips(outlines)?;
                let rounded_needs = PieceNeeds::regions(ShaderFeature::Edges, count);
                Ok(PackedClip {
                    words: [rounded_at, count, 1, outlines_at],
                    bounds: clip_bounds(clip)?,
                    needs: rounded_needs.and(outline_needs).clipped(),
                })
            }
        }
    }

    fn build_clip_lists(&mut self, clip: ClipStack) -> Result<ClipLists, GpuDrawError> {
        let (rounded_at, rounded_needs, rounded) = self.rounded_clips(clip)?;
        let (outlines_at, outline_needs, cutout_holes) = self.outline_clips(clip)?;
        Ok(ClipLists {
            at: [rounded_at, outlines_at],
            needs: rounded_needs.and(outline_needs).clipped(),
            outline_needs,
            rounded,
            cutout_holes,
        })
    }

    fn filtered_rounded_clips(&mut self, outlines: Vec<u32>) -> Result<u32, GpuDrawError> {
        if let Some(&at) = self.range_ref().filtered_clips_at.get(&outlines) {
            return Ok(at);
        }
        let at = (self.range().words).extend(outlines.iter().map(|&outline| [outline, 0, 0, 0]))?;
        self.range().filtered_clips_at.extend([(outlines, at)]);
        Ok(at)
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

    fn rounded_clips(
        &mut self,
        clip: ClipStack,
    ) -> Result<(u32, PieceNeeds, Vec<RoundedClip>), GpuDrawError> {
        let mut rounded = Vec::with_capacity(clip.shape_ids().len());
        for id in clip.shape_ids() {
            let outline = self.outline(id)?;
            rounded.push(RoundedClip {
                outline_at: outline.at,
                bands: outline.inscribed_bands,
            });
        }
        let needs = if rounded.is_empty() {
            PieceNeeds::default()
        } else {
            PieceNeeds::regions(ShaderFeature::Edges, entry_count(rounded.len())?)
        };
        let at =
            (self.range().words).extend(rounded.iter().map(|entry| [entry.outline_at, 0, 0, 0]))?;
        Ok((at, needs, rounded))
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

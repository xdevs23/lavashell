// SPDX-License-Identifier: GPL-3.0-only
use super::{encloses, encloses_any};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::needs::PieceNeeds;
use crate::packing::{Packing, entry_count};
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{ClipOutline, ClipSide, ClipStack, DrawError, PixelRect, Placement};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::{PlacementRecord, Words};
use lavashell_draw_shaders::shader_codes::{ClipOutlineKind, ShaderCode};

const THE_WHOLE_PLANE: [f32; 4] = [f32::MIN, f32::MIN, f32::MAX, f32::MAX];

#[derive(Clone, Copy, Debug, PartialEq)]
struct RoundedClip {
    outline_at: u32,
    bands: [Option<PixelRect>; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::packing) struct ClipLists {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::packing) enum PlacementClipShape {
    BoxOnly,
    Curved,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::packing) struct PackedClip {
    pub(in crate::packing) words: [u32; 4],
    pub(in crate::packing) bounds: [f32; 4],
    pub(in crate::packing) needs: PieceNeeds,
}

fn clip_bounds(clip: ClipStack) -> Result<[f32; 4], DrawError> {
    match clip.bounds() {
        Some(bounds) => narrow_to_f32(rect_edges(bounds)),
        None => Ok(THE_WHOLE_PLANE),
    }
}

fn clip_bounds_intersection(clip: ClipStack, quad: PixelRect) -> Option<PixelRect> {
    match clip.bounds() {
        Some(bounds) => quad.intersect(bounds),
        None => Some(quad),
    }
}

fn effective_clip_quad(clip: ClipStack, quad: PixelRect) -> PixelRect {
    clip_bounds_intersection(clip, quad).unwrap_or(quad)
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
    fn remaining_rounded_count(&self, effective: PixelRect) -> usize {
        (self.rounded.iter())
            .filter(|entry| !encloses_any(entry.bands, effective))
            .count()
    }

    fn has_edge_clips(&self, effective: PixelRect) -> bool {
        self.outline_needs != PieceNeeds::default() || self.remaining_rounded_count(effective) > 0
    }

    fn needs_within(&self, effective: PixelRect) -> Result<PieceNeeds, GpuDrawError> {
        let remaining = self.remaining_rounded_count(effective);
        let rounded_needs = if remaining == 0 {
            PieceNeeds::default()
        } else {
            PieceNeeds::regions(ShaderFeature::Edges, entry_count(remaining)?)
        };
        Ok(rounded_needs.and(self.outline_needs).clipped())
    }

    fn filter_for(&self, effective: PixelRect) -> FilteredRoundedClips {
        let [all_rounded_at, outlines_at] = self.at;
        let total = self.rounded.len();
        let kept_count = self.remaining_rounded_count(effective);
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
    fn with_clip_lists<Value>(
        &mut self,
        clip: ClipStack,
        read: impl FnOnce(&ClipLists) -> Value,
    ) -> Result<Value, GpuDrawError> {
        if let Some(lists) = self.range_ref().clips_at.get(&clip) {
            return Ok(read(lists));
        }
        let lists = self.build_clip_lists(clip)?;
        let value = read(&lists);
        self.range().clips_at.extend([(clip, lists)]);
        Ok(value)
    }

    pub(in crate::packing) fn clip(
        &mut self,
        clip: Option<ClipStack>,
    ) -> Result<PackedClip, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(PackedClip::default());
        };
        let ([rounded_at, outlines_at], count, needs) =
            self.with_clip_lists(clip, |lists| (lists.at, lists.rounded.len(), lists.needs))?;
        Ok(PackedClip {
            words: [rounded_at, entry_count(count)?, 1, outlines_at],
            bounds: clip_bounds(clip)?,
            needs,
        })
    }

    pub(in crate::packing) fn clip_needs_within(
        &mut self,
        clip: Option<ClipStack>,
        bounds: PixelRect,
    ) -> Result<PieceNeeds, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(PieceNeeds::default());
        };
        let Some(effective) = clip_bounds_intersection(clip, bounds) else {
            return Ok(PieceNeeds::default());
        };
        self.with_clip_lists(clip, |lists| lists.needs_within(effective))?
    }

    pub(in crate::packing) fn placement_clip_shape_within(
        &self,
        placement: Placement,
        local_quad: PixelRect,
    ) -> Result<PlacementClipShape, GpuDrawError> {
        let Some(clip) = placement.clip() else {
            return Ok(PlacementClipShape::BoxOnly);
        };
        if !self.shapes.outline_clips(clip).is_empty() {
            return Ok(PlacementClipShape::Curved);
        }
        let placed = placement.device_rect(local_quad);
        let Some(effective) = clip_bounds_intersection(clip, placed) else {
            return Ok(PlacementClipShape::BoxOnly);
        };
        if let Some(lists) = self.range_ref().clips_at.get(&clip) {
            return Ok(if lists.remaining_rounded_count(effective) == 0 {
                PlacementClipShape::BoxOnly
            } else {
                PlacementClipShape::Curved
            });
        }
        for id in clip.shape_ids() {
            let bands = self.shapes.shape(id).inscribed_bands()?;
            if !encloses_any(bands, effective) {
                return Ok(PlacementClipShape::Curved);
            }
        }
        Ok(PlacementClipShape::BoxOnly)
    }

    pub(in crate::packing) fn clip_if_edge_free(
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

    pub(in crate::packing) fn clip_within(
        &mut self,
        clip: Option<ClipStack>,
        quad: PixelRect,
    ) -> Result<PackedClip, GpuDrawError> {
        let Some(clip) = clip else {
            return Ok(PackedClip::default());
        };
        let effective = effective_clip_quad(clip, quad);
        let filtered = self.with_clip_lists(clip, |lists| lists.filter_for(effective))?;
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

    pub(in crate::packing) fn clip_cutout_holes(&self, clip: Option<ClipStack>) -> &[PixelRect] {
        clip.and_then(|clip| self.range_ref().clips_at.get(&clip))
            .map_or(&[], |lists| lists.cutout_holes.as_slice())
    }

    pub(in crate::packing) fn placement(
        &mut self,
        placement: Placement,
    ) -> Result<[u32; 4], GpuDrawError> {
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

    pub(in crate::packing) fn placement_record(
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
}

// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use super::axis_rrect::{AxisPlacementDependence, AxisRrectGeometry};
use super::geometry::{
    InstanceTemplate, OpPiece, covered_hole, edge_quads, instance_quads, paint_needs,
    record_with_clip,
};
use super::glyphs::OptionalMaskPlacement;
use super::needs::PieceNeeds;
use super::outlines::{PackedClip, PlacementClipShape};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    PixelRect, PrimitiveOp, PrimitivePaint, RoundedRectShape, ShadowInterior, ShadowMaskPlan,
    ShadowParameters, ShapeId,
};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::{BilinearMaskRecord, ShadowRecord};
use lavashell_draw_shaders::shader_codes::{MaskSampling, ShaderCode, ShapeKind};

const SHADOW_MASK_MAX_SIDE: u32 = 512;

fn bilinear_mask_shape(mask_at: u32) -> [u32; 4] {
    [
        ShapeKind::Glyph.code(),
        mask_at,
        0,
        MaskSampling::Bilinear.code(),
    ]
}

struct CutRim {
    caster: ShapeId,
    caster_shape: RoundedRectShape,
    bounds: PixelRect,
    quads: Vec<PixelRect>,
}

struct CutShadowEncoding {
    mask: Option<AtlasPage>,
    pure_shape: [u32; 4],
    pure_needs: PieceNeeds,
    cut_record: Option<u32>,
    cut_needs: PieceNeeds,
}

impl CutShadowEncoding {
    const fn is_cached_mask(&self) -> bool {
        self.cut_record.is_none()
    }

    fn cut_shape(&self, outline_at: u32) -> [u32; 4] {
        match self.cut_record {
            Some(shadow) => [
                ShapeKind::Shadow.code(),
                outline_at,
                shadow,
                ShadowInterior::Cut.code(),
            ],
            None => [
                ShapeKind::Cutout.code(),
                self.pure_shape[1],
                outline_at,
                MaskSampling::Bilinear.code(),
            ],
        }
    }

    fn axis_cut_shape(&self, caster_at: u32) -> [u32; 4] {
        [
            ShapeKind::AxisCutout.code(),
            self.pure_shape[1],
            caster_at,
            MaskSampling::Bilinear.code(),
        ]
    }
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn drawn_shadow_piece(
        &mut self,
        op: &PrimitiveOp,
        caster: ShapeId,
        params: &ShadowParameters,
        template: InstanceTemplate<Sampling>,
        quads: &[PixelRect],
    ) -> Result<Option<OpPiece<Sampling>>, GpuDrawError> {
        let (mask, shape, shape_needs) =
            if let Some((page, mask_at)) = self.try_cached_shadow_mask(op, params)? {
                (
                    Some(page),
                    bilinear_mask_shape(mask_at),
                    PieceNeeds::default(),
                )
            } else {
                (
                    None,
                    [
                        ShapeKind::Shadow.code(),
                        0,
                        self.shadow(params, caster)?,
                        ShadowInterior::Drawn.code(),
                    ],
                    PieceNeeds::feature(ShaderFeature::Shadow),
                )
            };
        self.shape_piece(
            shape,
            template.record,
            mask,
            template.image,
            quads,
            template.needs.and(shape_needs),
        )
    }

    pub(super) fn cut_shadow_pieces(
        &mut self,
        op: &PrimitiveOp,
        caster: ShapeId,
        params: &ShadowParameters,
        quad: PixelRect,
        clip: PackedClip,
        clip_holes: &[PixelRect],
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let caster_shape = self.shape(caster);
        let caster_box = caster_shape.bounds().covered_pixels().intersect(quad);
        let (outer_quads, rim) = match caster_box {
            Some(caster_box) => {
                let outer = edge_quads(quad, caster_box)
                    .into_iter()
                    .flat_map(|strip| instance_quads(strip, None, clip_holes))
                    .collect();
                let quads = instance_quads(caster_box, covered_hole(&caster_shape), clip_holes);
                let rim = quads
                    .iter()
                    .copied()
                    .reduce(PixelRect::union)
                    .map(|bounds| CutRim {
                        caster,
                        caster_shape,
                        bounds,
                        quads,
                    });
                (outer, rim)
            }
            None => (instance_quads(quad, None, clip_holes), None),
        };
        if outer_quads.is_empty() && rim.is_none() {
            return Ok(Vec::new());
        }
        let template = self.instance_template(op, clip)?;
        let paint = paint_needs(op.paint());
        let encoding = self.encode_cut_shadow(op, caster, params)?;
        let mut pieces = Vec::new();
        if clip.needs == PieceNeeds::default() {
            if let Some(piece) = self.shape_piece(
                encoding.pure_shape,
                template.record,
                encoding.mask,
                template.image.clone(),
                &outer_quads,
                template.needs.and(encoding.pure_needs),
            )? {
                pieces.push(piece);
            }
        } else {
            for strip in outer_quads {
                let strip_clip = self.clip_within(op.clip(), strip)?;
                let record = record_with_clip(template.record, strip_clip);
                let needs = strip_clip.needs.and(paint).and(encoding.pure_needs);
                if let Some(piece) = self.shape_piece(
                    encoding.pure_shape,
                    record,
                    encoding.mask,
                    template.image.clone(),
                    &[strip],
                    needs,
                )? {
                    pieces.push(piece);
                }
            }
        }
        if let Some(rim) = rim
            && let Some(piece) = self.cut_shadow_rim_piece(op, &rim, &encoding, template, paint)?
        {
            pieces.push(piece);
        }
        Ok(pieces)
    }

    fn cut_shadow_rim_piece(
        &mut self,
        op: &PrimitiveOp,
        rim: &CutRim,
        encoding: &CutShadowEncoding,
        template: InstanceTemplate<Sampling>,
        paint: PieceNeeds,
    ) -> Result<Option<OpPiece<Sampling>>, GpuDrawError> {
        let rim_clip = self.clip_within(op.clip(), rim.bounds)?;
        let record = record_with_clip(template.record, rim_clip);
        let axis_eligible = if encoding.is_cached_mask()
            && rim_clip.needs == PieceNeeds::default()
            && let Some(geometry) = AxisRrectGeometry::of(&rim.caster_shape)
        {
            geometry.record()?
        } else {
            None
        };
        let (shape, needs, dependence) = match axis_eligible {
            Some((axis_record, is_sharp))
                if self.placement_clip_shape_within(op.placement(), rim.bounds)?
                    == PlacementClipShape::BoxOnly =>
            {
                let packed = self.store_axis_rrect(rim.caster, axis_record, is_sharp)?;
                (
                    encoding.axis_cut_shape(packed.at),
                    rim_clip.needs.and(paint),
                    AxisPlacementDependence::RequiresBoxPlacementClip(rim.bounds),
                )
            }
            eligible => {
                let outline_at = self.outline(rim.caster)?.at;
                let dependence = if eligible.is_some() {
                    AxisPlacementDependence::BlockedByCurvedPlacementClip(rim.bounds)
                } else {
                    AxisPlacementDependence::None
                };
                (
                    encoding.cut_shape(outline_at),
                    rim_clip.needs.and(paint).and(encoding.cut_needs),
                    dependence,
                )
            }
        };
        Ok(self
            .shape_piece(
                shape,
                record,
                encoding.mask,
                template.image,
                &rim.quads,
                needs,
            )?
            .map(|piece| piece.with_axis_placement(dependence)))
    }

    fn encode_cut_shadow(
        &mut self,
        op: &PrimitiveOp,
        caster: ShapeId,
        params: &ShadowParameters,
    ) -> Result<CutShadowEncoding, GpuDrawError> {
        if let Some((page, mask_at)) = self.try_cached_shadow_mask(op, params)? {
            return Ok(CutShadowEncoding {
                mask: Some(page),
                pure_shape: bilinear_mask_shape(mask_at),
                pure_needs: PieceNeeds::default(),
                cut_record: None,
                cut_needs: PieceNeeds::regions(ShaderFeature::Edges, 1),
            });
        }
        let shadow = self.shadow(params, caster)?;
        let pure_needs = PieceNeeds::feature(ShaderFeature::Shadow);
        Ok(CutShadowEncoding {
            mask: None,
            pure_shape: [
                ShapeKind::Shadow.code(),
                0,
                shadow,
                ShadowInterior::Drawn.code(),
            ],
            pure_needs,
            cut_record: Some(shadow),
            cut_needs: pure_needs.and(PieceNeeds::regions(ShaderFeature::Edges, 1)),
        })
    }

    fn try_cached_shadow_mask(
        &mut self,
        op: &PrimitiveOp,
        params: &ShadowParameters,
    ) -> Result<Option<(AtlasPage, u32)>, GpuDrawError> {
        if matches!(op.paint(), PrimitivePaint::Program(_)) {
            return Ok(None);
        }
        let max_side = self.atlas.largest_page_side().min(SHADOW_MASK_MAX_SIDE);
        let Some(plan) = ShadowMaskPlan::of(params, max_side) else {
            return Ok(None);
        };
        let OptionalMaskPlacement::Placed(slot) =
            self.place_optional_mask(plan.key(), || plan.rasterize(params).map(Some))?
        else {
            return Ok(None);
        };
        let [origin_x, origin_y] = plan.origin();
        let [step_x, step_y] = plan.step();
        let record = BilinearMaskRecord {
            tile: [slot.left, slot.top, slot.width, slot.height],
            mapping: narrow_to_f32([
                origin_x,
                origin_y,
                1.0 / f64::from(step_x),
                1.0 / f64::from(step_y),
            ])?,
        };
        let at = self.range().words.push(&record)?;
        Ok(Some((AtlasPage::of(&slot), at)))
    }

    pub(super) fn shadow(
        &mut self,
        params: &ShadowParameters,
        caster: ShapeId,
    ) -> Result<u32, GpuDrawError> {
        let caster = self.shape(caster);
        let [m0, m1, m2, m3, m4, m5] = params.local_from_device().matrix();
        let [top_left, top_right, bottom_right, bottom_left] = (caster.radii())
            .clockwise_from_top_left()
            .map(|radius| [radius.x(), radius.y()]);
        let pair = |[a, b]: [f64; 2], [c, d]: [f64; 2]| narrow_to_f32([a, b, c, d]);
        let record = ShadowRecord {
            x_row: narrow_to_f32([m0, m2, m4, params.sigma().get()])?,
            y_row: narrow_to_f32([m1, m3, m5, params.reach()])?,
            caster: narrow_to_f32(rect_edges(caster.rect()))?,
            upper_corners: pair(top_left, top_right)?,
            lower_corners: pair(bottom_right, bottom_left)?,
        };
        self.range().words.push(&record)
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use super::geometry::{OpPiece, edge_quads, instance_quads, paint_needs, record_with_clip};
use super::needs::PieceNeeds;
use super::outlines::PackedClip;
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{PixelRect, PrimitiveOp, ShadowInterior, ShadowParameters, ShapeId};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::ShadowRecord;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};

struct CutRim {
    outline_at: u32,
    bounds: PixelRect,
    quads: Vec<PixelRect>,
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn cut_shadow_pieces(
        &mut self,
        op: &PrimitiveOp,
        caster: ShapeId,
        params: &ShadowParameters,
        quad: PixelRect,
        clip: PackedClip,
        clip_holes: &[PixelRect],
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let caster_box = self.shape(caster).bounds().covered_pixels().intersect(quad);
        let (outer_quads, rim) = match caster_box {
            Some(caster_box) => {
                let outline = self.outline(caster)?;
                let outer = edge_quads(quad, caster_box)
                    .into_iter()
                    .flat_map(|strip| instance_quads(strip, None, clip_holes))
                    .collect();
                let quads = instance_quads(caster_box, outline.hole, clip_holes);
                let rim = quads
                    .iter()
                    .copied()
                    .reduce(PixelRect::union)
                    .map(|bounds| CutRim {
                        outline_at: outline.at,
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
        let shadow = self.shadow(params, caster)?;
        let pure_shape = [
            ShapeKind::Shadow.code(),
            0,
            shadow,
            ShadowInterior::Drawn.code(),
        ];
        let pure_needs = PieceNeeds::feature(ShaderFeature::Shadow);
        let mut pieces = Vec::new();
        if clip.needs == PieceNeeds::default() {
            if let Some(piece) = self.shape_piece(
                pure_shape,
                template.record,
                template.image.clone(),
                &outer_quads,
                template.needs.and(pure_needs),
            )? {
                pieces.push(piece);
            }
        } else {
            for strip in outer_quads {
                let strip_clip = self.clip_within(op.clip(), strip)?;
                let record = record_with_clip(template.record, strip_clip);
                let needs = strip_clip.needs.and(paint).and(pure_needs);
                if let Some(piece) =
                    self.shape_piece(pure_shape, record, template.image.clone(), &[strip], needs)?
                {
                    pieces.push(piece);
                }
            }
        }
        if let Some(rim) = rim {
            let rim_clip = self.clip_within(op.clip(), rim.bounds)?;
            let cut_shape = [
                ShapeKind::Shadow.code(),
                rim.outline_at,
                shadow,
                ShadowInterior::Cut.code(),
            ];
            let cut_needs = pure_needs.and(PieceNeeds::regions(ShaderFeature::Edges, 1));
            let record = record_with_clip(template.record, rim_clip);
            let needs = rim_clip.needs.and(paint).and(cut_needs);
            if let Some(piece) =
                self.shape_piece(cut_shape, record, template.image, &rim.quads, needs)?
            {
                pieces.push(piece);
            }
        }
        Ok(pieces)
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

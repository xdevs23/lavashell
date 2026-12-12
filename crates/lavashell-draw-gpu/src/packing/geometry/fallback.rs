// SPDX-License-Identifier: GPL-3.0-only
use super::{OpPiece, edge_quads, record_with_clip};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::Packing;
use crate::packing::axis_rrect::AxisRrectGeometry;
use crate::packing::outlines::{ClipRegion, PackedClip};
use lavashell_draw::{PixelRect, PrimitiveOp, ShapeId};

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn rounded_rect_pieces(
        &mut self,
        op: &PrimitiveOp,
        shape: ShapeId,
        quad: PixelRect,
        clip: PackedClip,
        drawn_shape: Option<AxisRrectGeometry>,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let outline = self.outline(shape)?;
        let interior = (outline.is_rounded())
            .then(|| outline.interior_pixels(quad))
            .transpose()?
            .flatten();
        let interior_clip = interior
            .map(|rect| self.clip_if_edge_free(op.clip(), rect))
            .transpose()?
            .flatten();
        let (Some(interior), Some(interior_clip)) = (interior, interior_clip) else {
            let template = self.instance_template(op, clip)?;
            let needs = template.needs.and(outline.fill_needs());
            return Ok(self
                .shape_piece(
                    outline.filled_within(&[quad])?,
                    template.record,
                    None,
                    template.image,
                    &[quad],
                    needs,
                )?
                .into_iter()
                .collect());
        };
        let template = self.instance_template(op, clip)?;
        let paint = template.paint_needs;
        let mut pieces = Vec::with_capacity(2);
        let interior_record = record_with_clip(template.record, interior_clip);
        if let Some(piece) = self.shape_piece(
            outline.rect_shape_words_within(&[interior])?,
            interior_record,
            None,
            template.image.clone(),
            &[interior],
            paint,
        )? {
            pieces.push(piece);
        }
        let rim_quads = edge_quads(quad, interior);
        if let Some(rim_bounds) = rim_quads.iter().copied().reduce(PixelRect::union) {
            let rim_clip = self.clip_within(
                op.clip(),
                ClipRegion::with_axis_shape(rim_bounds, drawn_shape),
            )?;
            let rim_record = record_with_clip(template.record, rim_clip);
            let rim_needs = rim_clip.needs.and(paint).and(outline.fill_needs());
            if let Some(piece) = self.shape_piece(
                outline.filled_within(&rim_quads)?,
                rim_record,
                None,
                template.image,
                &rim_quads,
                rim_needs,
            )? {
                pieces.push(piece);
            }
        }
        Ok(pieces)
    }
}

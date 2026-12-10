// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use super::axis_rrect::AxisPlacementDependence;
use super::geometry::{InstanceTemplate, OpPiece};
use super::needs::PieceNeeds;
use crate::error::{CountedValue, GpuDrawError};
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::{AtlasPage, MaskUpload};
use crate::steps::ImageTexture;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    AffineTransform, AtlasFormat, AtlasMaskKey, AtlasPlacement, AtlasSlot, DrawError, FillRule,
    GlyphDrawing, GlyphMask, GlyphMaskKey, GlyphMaskPixels, GlyphMasks, GlyphsShape, PathShape,
    PixelRect,
};
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::shader_codes::{MaskSampling, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Coverage, ShaderFeature};

struct PendingMaskBatch {
    page: AtlasPage,
    bounds: PixelRect,
    first_instance: u32,
}

struct GlyphDraw<'draw, Sampling> {
    masks: &'draw dyn GlyphMasks,
    template: InstanceRecord,
    area: PixelRect,
    image: Option<ImageTexture<Sampling>>,
    needs: PieceNeeds,
    pending: Option<PendingMaskBatch>,
    pieces: Vec<OpPiece<Sampling>>,
}

pub(super) enum OptionalMaskPlacement {
    Placed(AtlasSlot),
    Empty,
    Fallback,
}

const fn coverage_of(format: AtlasFormat) -> Coverage {
    match format {
        AtlasFormat::R8 | AtlasFormat::R16F => Coverage::Shared,
        AtlasFormat::Rgba8 | AtlasFormat::Rgba16F => Coverage::PerChannel,
    }
}

const fn mask_sampling_of(format: AtlasFormat) -> MaskSampling {
    match format {
        AtlasFormat::R8 | AtlasFormat::R16F => MaskSampling::SingleChannel,
        AtlasFormat::Rgba8 | AtlasFormat::Rgba16F => MaskSampling::Rgba,
    }
}

pub(super) fn texel_offset(slot_edge: u32, placed_edge: i32) -> Result<u32, GpuDrawError> {
    let offset = i32::try_from(i64::from(slot_edge) - i64::from(placed_edge))
        .map_err(GpuDrawError::range(CountedValue::PixelCoordinate))?;
    Ok(bytemuck::cast(offset))
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn glyphs(
        &mut self,
        glyphs: &GlyphsShape,
        template: InstanceTemplate<Sampling>,
        area: PixelRect,
    ) -> Result<Vec<OpPiece<Sampling>>, GpuDrawError> {
        let mut draw = GlyphDraw {
            masks: glyphs.run().masks(),
            template: template.record,
            area,
            image: template.image,
            needs: template.needs,
            pending: None,
            pieces: Vec::new(),
        };
        for drawing in glyphs.drawings_within(area) {
            match drawing? {
                GlyphDrawing::Mask { key, origin } => {
                    self.glyph_mask(&mut draw, key, origin)?;
                    self.read_mask(AtlasMaskKey::Glyph(key));
                }
                GlyphDrawing::Outline { key, transform } => {
                    self.glyph_outline(&mut draw, key, transform)?;
                }
            }
        }
        self.flush_masks(&mut draw)?;
        Ok(draw.pieces)
    }

    fn glyph_mask(
        &mut self,
        draw: &mut GlyphDraw<'_, Sampling>,
        key: GlyphMaskKey,
        origin: [i32; 2],
    ) -> Result<(), GpuDrawError> {
        let slot = if let Some(slot) = self.atlas.resident(&key) {
            slot
        } else {
            let rasterized = (draw.masks.rasterize(&key))
                .map_err(|failure| DrawError::RasterizeGlyph { key, failure })?;
            let Some(mask) = rasterized else {
                return Ok(());
            };
            match self.atlas.place(key, &mask).map_err(GpuDrawError::from)? {
                AtlasPlacement::Uploaded(slot) => {
                    self.stage_mask(slot, &mask)?;
                    slot
                }
                AtlasPlacement::Resident(slot) => slot,
                AtlasPlacement::LargerThanAPage => {
                    let [x, y] = origin;
                    let at_origin = AffineTransform::translation(f64::from(x), f64::from(y))?;
                    return self.glyph_outline(draw, key, at_origin);
                }
            }
        };
        let [x, y] = origin;
        let (Some(left), Some(top)) = (x.checked_add(slot.mask_left), y.checked_add(slot.mask_top))
        else {
            return Err(DrawError::GeometryOverflow.into());
        };
        let placed = PixelRect::from_origin_size(
            f64::from(left),
            f64::from(top),
            f64::from(slot.width),
            f64::from(slot.height),
        )?;
        let Some(quad) = placed.intersect(draw.area).map(PixelRect::covered_pixels) else {
            return Ok(());
        };
        let record = InstanceRecord {
            quad: narrow_to_f32(rect_edges(quad))?,
            shape: [
                ShapeKind::Glyph.code(),
                texel_offset(slot.left, left)?,
                texel_offset(slot.top, top)?,
                mask_sampling_of(slot.format).code(),
            ],
            ..draw.template
        };
        self.push_mask(draw, AtlasPage::of(&slot), quad, record)
    }

    fn push_mask(
        &mut self,
        draw: &mut GlyphDraw<'_, Sampling>,
        page: AtlasPage,
        quad: PixelRect,
        record: InstanceRecord,
    ) -> Result<(), GpuDrawError> {
        if let Some(pending) = &draw.pending
            && (pending.page != page || quad.overlaps(pending.bounds))
        {
            self.flush_masks(draw)?;
        }
        let instances = &mut self.range().instances;
        if let Some(pending) = &mut draw.pending {
            pending.bounds = pending.bounds.union(quad);
        } else {
            let first_instance = u32::try_from(instances.len())
                .map_err(GpuDrawError::range(CountedValue::InstanceCount))?;
            draw.pending = Some(PendingMaskBatch {
                page,
                bounds: quad,
                first_instance,
            });
        }
        instances.push(record);
        Ok(())
    }

    fn flush_masks(&mut self, draw: &mut GlyphDraw<'_, Sampling>) -> Result<(), GpuDrawError> {
        let Some(pending) = draw.pending.take() else {
            return Ok(());
        };
        let end_instance = u32::try_from(self.range().instances.len())
            .map_err(GpuDrawError::range(CountedValue::InstanceCount))?;
        draw.pieces.push(OpPiece {
            range: self.target,
            bounds: pending.bounds,
            coverage: coverage_of(pending.page.format),
            mask: Some(pending.page),
            image: draw.image.clone(),
            instances: pending.first_instance..end_instance,
            needs: draw.needs,
            axis_placement: AxisPlacementDependence::None,
        });
        Ok(())
    }

    fn glyph_outline(
        &mut self,
        draw: &mut GlyphDraw<'_, Sampling>,
        key: GlyphMaskKey,
        transform: AffineTransform,
    ) -> Result<(), GpuDrawError> {
        let outline = (draw.masks.outline(&key))
            .map_err(|failure| DrawError::RasterizeGlyph { key, failure })?;
        let Some(path) = outline
            .map(|outline| PathShape::of_glyph_outline(&outline, transform))
            .transpose()?
            .flatten()
        else {
            return Ok(());
        };
        let Some(quad) = (path.bounds().intersect(draw.area)).map(PixelRect::covered_pixels) else {
            return Ok(());
        };
        self.flush_masks(draw)?;
        let record = InstanceRecord {
            quad: narrow_to_f32(rect_edges(quad))?,
            shape: [
                ShapeKind::Path.code(),
                self.path(&path)?,
                FillRule::NonZero.code(),
                0,
            ],
            ..draw.template
        };
        let instances = self.pack_instances([record])?;
        draw.pieces.push(OpPiece {
            range: self.target,
            bounds: quad,
            coverage: Coverage::Shared,
            mask: None,
            image: draw.image.clone(),
            instances,
            needs: draw.needs.and(PieceNeeds::regions(ShaderFeature::Paths, 1)),
            axis_placement: AxisPlacementDependence::None,
        });
        Ok(())
    }

    pub(super) fn place_optional_mask(
        &mut self,
        key: AtlasMaskKey,
        rasterize: impl FnOnce() -> Result<Option<GlyphMask>, DrawError>,
    ) -> Result<OptionalMaskPlacement, GpuDrawError> {
        let slot = if let Some(slot) = self.atlas.resident_mask(&key) {
            slot
        } else {
            let Some(mask) = rasterize()? else {
                return Ok(OptionalMaskPlacement::Empty);
            };
            match self.atlas.try_place_optional(key.clone(), &mask) {
                Some(AtlasPlacement::Uploaded(slot)) => {
                    self.stage_mask(slot, &mask)?;
                    slot
                }
                Some(AtlasPlacement::Resident(slot)) => slot,
                Some(AtlasPlacement::LargerThanAPage) | None => {
                    return Ok(OptionalMaskPlacement::Fallback);
                }
            }
        };
        self.read_mask(key);
        Ok(OptionalMaskPlacement::Placed(slot))
    }

    pub(super) fn stage_mask(
        &mut self,
        slot: AtlasSlot,
        mask: &GlyphMask,
    ) -> Result<(), GpuDrawError> {
        let texels = match mask.pixels() {
            GlyphMaskPixels::R8(levels) => levels.as_slice(),
            GlyphMaskPixels::Rgba8(levels) => bytemuck::cast_slice(levels),
            GlyphMaskPixels::R16F(levels) => bytemuck::cast_slice(levels),
            GlyphMaskPixels::Rgba16F(levels) => bytemuck::cast_slice(levels),
        };
        let staging = self.data.mask_staging.of(slot.format);
        let size = [slot.width, slot.height];
        let texels = self.data.staged_bytes.stage_texels(staging, size, texels)?;
        self.data.mask_uploads.push(MaskUpload { slot, texels });
        Ok(())
    }
}

#[cfg(test)]
mod tests;

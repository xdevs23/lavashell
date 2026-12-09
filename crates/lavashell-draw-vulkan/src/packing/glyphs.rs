// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use super::geometry::{InstanceTemplate, OpPiece};
use super::needs::PieceNeeds;
use crate::error::{CountedValue, VulkanDrawError};
use crate::glyph_pages::{AtlasPage, MaskUpload, color_format};
use crate::steps::ImageTexture;
use crate::word_space::{floats, rect_edges};
use lavashell_draw::{
    AffineTransform, AtlasFormat, AtlasPlacement, AtlasSlot, DrawError, FillRule, GlyphDrawing,
    GlyphMask, GlyphMaskKey, GlyphMaskPixels, GlyphMasks, GlyphsShape, PathShape, PixelRect,
};
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Coverage, ShaderFeature};

struct GlyphDraw<'draw> {
    masks: &'draw dyn GlyphMasks,
    template: InstanceRecord,
    area: PixelRect,
    image: Option<ImageTexture>,
    needs: PieceNeeds,
    pieces: Vec<OpPiece>,
}

const fn coverage_of(format: AtlasFormat) -> Coverage {
    match format {
        AtlasFormat::R8 => Coverage::Shared,
        AtlasFormat::Rgba8 => Coverage::PerChannel,
    }
}

fn texel_offset(slot_edge: u32, placed_edge: i32) -> Result<u32, VulkanDrawError> {
    let offset = i32::try_from(i64::from(slot_edge) - i64::from(placed_edge))
        .map_err(VulkanDrawError::range(CountedValue::PixelCoordinate))?;
    Ok(bytemuck::cast(offset))
}

impl Packing<'_> {
    pub(super) fn glyphs(
        &mut self,
        glyphs: &GlyphsShape,
        template: InstanceTemplate,
        area: PixelRect,
    ) -> Result<Vec<OpPiece>, DrawError> {
        let mut draw = GlyphDraw {
            masks: glyphs.run().masks(),
            template: template.record,
            area,
            image: template.image,
            needs: template.needs,
            pieces: Vec::new(),
        };
        for drawing in glyphs.drawings_within(area) {
            match drawing? {
                GlyphDrawing::Mask { key, origin } => {
                    self.glyph_mask(&mut draw, key, origin)?;
                    self.read_mask(key);
                }
                GlyphDrawing::Outline { key, transform } => {
                    self.glyph_outline(&mut draw, key, transform)?;
                }
            }
        }
        Ok(draw.pieces)
    }

    fn glyph_mask(
        &mut self,
        draw: &mut GlyphDraw<'_>,
        key: GlyphMaskKey,
        origin: [i32; 2],
    ) -> Result<(), DrawError> {
        let slot = if let Some(slot) = self.atlas.resident(&key) {
            slot
        } else {
            let rasterized = (draw.masks.rasterize(&key))
                .map_err(|failure| DrawError::RasterizeGlyph { key, failure })?;
            let Some(mask) = rasterized else {
                return Ok(());
            };
            match self
                .atlas
                .place(key, &mask)
                .map_err(VulkanDrawError::from)?
            {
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
            return Err(DrawError::GeometryOverflow);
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
            quad: floats(rect_edges(quad))?,
            shape: [
                ShapeKind::Glyph.code(),
                texel_offset(slot.left, left)?,
                texel_offset(slot.top, top)?,
                slot.format.code(),
            ],
            ..draw.template
        };
        let instances = self.pack_instances([record])?;
        draw.pieces.push(OpPiece {
            range: self.target,
            bounds: quad,
            coverage: coverage_of(slot.format),
            mask: Some(AtlasPage::of(&slot)),
            image: draw.image.clone(),
            instances,
            needs: draw.needs,
        });
        Ok(())
    }

    fn glyph_outline(
        &mut self,
        draw: &mut GlyphDraw<'_>,
        key: GlyphMaskKey,
        transform: AffineTransform,
    ) -> Result<(), DrawError> {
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
        let record = InstanceRecord {
            quad: floats(rect_edges(quad))?,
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
        });
        Ok(())
    }

    fn stage_mask(&mut self, slot: AtlasSlot, mask: &GlyphMask) -> Result<(), VulkanDrawError> {
        let texels = match mask.pixels() {
            GlyphMaskPixels::R8(levels) => levels.as_slice(),
            GlyphMaskPixels::Rgba8(levels) => bytemuck::cast_slice(levels),
        };
        let format = color_format(slot.format);
        let offset = self.data.staged_bytes.stage_texels(format, texels)?;
        self.data.mask_uploads.push(MaskUpload { slot, offset });
        Ok(())
    }
}

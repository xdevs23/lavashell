// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::PackedPaint;
use super::{ExternalImages, Packing, entry_count};
use crate::shader_codes::{BrushKind, ExternalFiltering, ShaderCode};
use crate::steps::ImageTexture;
use crate::uploaded_images::{ImageKey, ImageLevels, ImageUse};
use lavashell_draw::{
    AffineTransform, DrawError, ExternalColor, ExternalImageId, ImageBrush, ImageHandle,
    ImageSource, PixelRange, mip_level_of_detail, narrow_f64_to_f32,
};
use lavashell_vulkan::{BoundExternalImage, ExternalBindings, ExternalSampling};

// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#formats-requiring-sampler-ycbcr-conversion
const CONVERTED_CROP_INSET: f32 = 1.0;
const RGBA_CROP_INSET: f32 = 0.5;

const fn crop_inset(sampling: ExternalSampling) -> f32 {
    match sampling {
        ExternalSampling::Rgba => RGBA_CROP_INSET,
        ExternalSampling::Converted(_) => CONVERTED_CROP_INSET,
    }
}

const fn filtering(sampling: ExternalSampling) -> ExternalFiltering {
    match sampling {
        ExternalSampling::Rgba => ExternalFiltering::BetweenDecodedTexels,
        ExternalSampling::Converted(_) => ExternalFiltering::InTheConversion,
    }
}

fn range_words(range: &PixelRange) -> [u32; 4] {
    [
        range.columns.start,
        range.rows.start,
        range.columns.end,
        range.rows.end,
    ]
}

impl Packing<'_> {
    pub(super) fn image(
        &mut self,
        brush: &ImageBrush,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint, DrawError> {
        match (&brush.image, self.root.external) {
            (ImageSource::Decoded { image: handle, .. }, _) => {
                self.uploaded(brush, handle, paint_from_local)
            }
            (ImageSource::External { .. }, ExternalImages::Host(pixels)) => {
                let handle = pixels.handle_of(&brush.image)?.clone();
                self.uploaded(brush, &handle, paint_from_local)
            }
            (
                ImageSource::External {
                    image, crop, color, ..
                },
                ExternalImages::Bound(bindings),
            ) => self.bound(brush, (image, crop, *color), bindings, paint_from_local),
        }
    }

    fn uploaded(
        &mut self,
        brush: &ImageBrush,
        handle: &ImageHandle,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint, DrawError> {
        let sampling = brush.image.sampling();
        let image_from_local = brush.image_from(paint_from_local)?;
        let levels = ImageLevels::of(sampling);
        let extent = handle.pixels().extent();
        let places = levels.places(extent)?;
        let detail = narrow_f64_to_f32(mip_level_of_detail(image_from_local).max(0.0))?;
        let codes = [
            sampling.code(),
            entry_count(places.len())?,
            detail.to_bits(),
            0,
        ];
        let readable = range_words(&brush.image.readable(extent));
        let at = self
            .range()
            .words
            .extend(
                [codes, readable]
                    .into_iter()
                    .chain(places.iter().map(|place| {
                        [
                            place.left,
                            place.top,
                            place.extent.width(),
                            place.extent.height(),
                        ]
                    })),
            )?;
        let key = ImageKey {
            id: handle.id(),
            levels,
        };
        let used = ImageUse {
            key,
            handle: handle.clone(),
        };
        self.data.image_uses.push(used.clone());
        self.read_image(&brush.image, used);
        Ok(PackedPaint {
            paint: [BrushKind::Image.code(), at, 0, 0],
            color: [0.0; 4],
            from_local: image_from_local,
            image: Some(ImageTexture::Uploaded(key)),
        })
    }

    fn bound(
        &mut self,
        brush: &ImageBrush,
        (image, crop, color): (&ExternalImageId, &PixelRange, ExternalColor),
        bindings: &ExternalBindings,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint, DrawError> {
        let bound: &BoundExternalImage =
            (bindings.get(image)).ok_or_else(|| DrawError::UnboundExternalImage(image.clone()))?;
        let sampling = bound.sampler().sampling();
        let extent = bound.view().image().extent();
        let codes = [
            brush.image.sampling().code(),
            color.transfer.code(),
            color.alpha.code(),
            crop_inset(sampling).to_bits(),
        ];
        let at = (self.range().words).extend([
            codes,
            range_words(crop),
            [extent.width, extent.height, filtering(sampling).code(), 0],
        ])?;
        self.data.external_uses.push(image.clone());
        self.read_bound(image);
        Ok(PackedPaint {
            paint: [BrushKind::Image.code(), at, 0, 0],
            color: [0.0; 4],
            from_local: brush.image_from(paint_from_local)?,
            image: Some(ImageTexture::External {
                image: image.clone(),
                sampling,
            }),
        })
    }
}

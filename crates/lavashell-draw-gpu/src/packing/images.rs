// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::PackedPaint;
use super::needs::PieceNeeds;
use super::{Packing, entry_count};
use crate::error::GpuDrawError;
use crate::frame_inputs::{BoundExternalImages, ExternalSamplingKey};
use crate::steps::ImageTexture;
use crate::uploaded_images::{ImageKey, ImageLevels, ImageUse};
use lavashell_draw::{
    AffineTransform, ColorPrimaries, DrawError, ExternalColor, ExternalImageId, ExternalToneMap,
    GamutMatrix, ImageBrush, ImageHandle, ImageSource, PixelRange, mip_level_of_detail,
    narrow_f64_to_f32,
};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ToneMapMode};

fn range_words(range: &PixelRange) -> [u32; 4] {
    [
        range.columns.start,
        range.rows.start,
        range.columns.end,
        range.rows.end,
    ]
}

fn row_words(matrix: GamutMatrix) -> Result<[[u32; 4]; 3], DrawError> {
    let [red, green, blue] = matrix.rows();
    let words = |[from_red, from_green, from_blue]: [f64; 3]| -> Result<[u32; 4], DrawError> {
        Ok([
            narrow_f64_to_f32(from_red)?.to_bits(),
            narrow_f64_to_f32(from_green)?.to_bits(),
            narrow_f64_to_f32(from_blue)?.to_bits(),
            0,
        ])
    };
    Ok([words(red)?, words(green)?, words(blue)?])
}

fn tone_map_words(tone_map: ExternalToneMap) -> Result<[[u32; 4]; 2], DrawError> {
    match tone_map {
        ExternalToneMap::None => Ok([[ToneMapMode::None.code(), 0, 0, 0], [0; 4]]),
        ExternalToneMap::Bt2390(mapping) => Ok([
            [ToneMapMode::Bt2390.code(), 0, 0, 0],
            [
                narrow_f64_to_f32(mapping.pq_source_peak())?.to_bits(),
                narrow_f64_to_f32(mapping.normalized_target_peak())?.to_bits(),
                narrow_f64_to_f32(mapping.knee_start())?.to_bits(),
                narrow_f64_to_f32(mapping.target_peak())?.to_bits(),
            ],
        ]),
        ExternalToneMap::ExtendedLinear(target_peak) => Ok([
            [ToneMapMode::ExtendedLinear.code(), 0, 0, 0],
            [0, 0, 0, narrow_f64_to_f32(target_peak.get())?.to_bits()],
        ]),
    }
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn image(
        &mut self,
        brush: &ImageBrush,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint<Sampling>, GpuDrawError> {
        match &brush.image {
            ImageSource::Decoded { image: handle, .. } => {
                self.uploaded(brush, handle, paint_from_local)
            }
            ImageSource::External {
                image, crop, color, ..
            } => {
                let bindings = self.root.external;
                self.bound(brush, (image, crop, *color), bindings, paint_from_local)
            }
        }
    }

    fn uploaded(
        &mut self,
        brush: &ImageBrush,
        handle: &ImageHandle,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint<Sampling>, GpuDrawError> {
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
            needs: PieceNeeds::default(),
        })
    }

    fn bound(
        &mut self,
        brush: &ImageBrush,
        (image, crop, color): (&ExternalImageId, &PixelRange, ExternalColor),
        bindings: &dyn BoundExternalImages<Sampling = Sampling>,
        paint_from_local: AffineTransform,
    ) -> Result<PackedPaint<Sampling>, GpuDrawError> {
        let bound = (bindings.sampled(image))
            .ok_or_else(|| DrawError::UnboundExternalImage(image.clone()))?;
        let extent = bound.extent;
        let codes = [
            brush.image.sampling().code(),
            color.transfer.code(),
            color.alpha.code(),
            bound.crop_inset.to_bits(),
        ];
        let [red, green, blue] = row_words(color.primaries.to_primaries(ColorPrimaries::Rec2020))?;
        let tone_map = ExternalToneMap::for_surface(color.transfer, self.root.output_headroom);
        let [tone_map_header, tone_map_params] = tone_map_words(tone_map)?;
        let at = (self.range().words).extend([
            codes,
            range_words(crop),
            [extent.width, extent.height, bound.filtering.code(), 0],
            red,
            green,
            blue,
            tone_map_header,
            tone_map_params,
        ])?;
        self.data.external_uses.push(image.clone());
        self.read_bound(image, color.transfer, tone_map);
        Ok(PackedPaint {
            paint: [BrushKind::Image.code(), at, 0, 0],
            color: [0.0; 4],
            from_local: brush.image_from(paint_from_local)?,
            image: Some(ImageTexture::External {
                image: image.clone(),
                sampling: bound.sampling,
            }),
            needs: PieceNeeds::default(),
        })
    }
}

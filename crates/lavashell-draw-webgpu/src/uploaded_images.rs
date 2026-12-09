// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebGpuDrawError;
use crate::frame_passes::{DrawBindings, PassPlanner, TRANSPARENT};
use crate::pipelines::{LEVEL_FORMAT, PipelineKey, WORKING_FORMAT};
use crate::textures::{TargetTexture, texel_region, texel_staging, texture_size};
use crate::uploads::TexelUpload;
use lavashell_draw::DrawError;
use lavashell_draw_gpu::{
    CountedValue, HeldImages, ImageKey, ImageLevels, ImageUse, LevelPlace, StagedBytes,
};
use lavashell_enum_values::FlagSet;
use lavashell_webgpu::{
    ColorLoad, TexelOrigin, TexelRegion, TextureDescription, TextureSize, TextureUse, TextureUses,
    TextureWrite, WebGpuDevice,
};
use std::sync::Arc;

pub(crate) struct LevelChain {
    places: Vec<LevelPlace>,
}

struct ImageWrite {
    key: ImageKey,
    texels: TexelUpload,
}

#[derive(Default)]
pub(crate) struct UploadedImages {
    planned: lavashell_draw_gpu::UploadedImages<TargetTexture>,
}

pub(crate) struct FrameImages {
    planned: lavashell_draw_gpu::FrameImages<TargetTexture, LevelChain>,
    writes: Vec<ImageWrite>,
}

struct HalvedLevel {
    place: LevelPlace,
    target: TargetTexture,
}

pub(crate) struct GeneratedLevels<'frame> {
    image: &'frame TargetTexture,
    base: LevelPlace,
    levels: Vec<HalvedLevel>,
}

fn image_uses(levels: ImageLevels) -> TextureUses {
    let sampled_upload = TextureUses::new([TextureUse::Sampled, TextureUse::CopyDestination]);
    match levels {
        ImageLevels::Base => sampled_upload,
        ImageLevels::MipChain => sampled_upload.with(TextureUse::RenderAttachment),
    }
}

fn place_size(place: LevelPlace) -> Result<TextureSize, WebGpuDrawError> {
    texture_size(place.extent.width(), place.extent.height())
        .ok_or(WebGpuDrawError::too_large(CountedValue::PixelCoordinate))
}

fn upload(
    device: &Arc<WebGpuDevice>,
    image_use: &ImageUse,
    staged: &mut StagedBytes,
    writes: &mut Vec<ImageWrite>,
) -> Result<(TargetTexture, Option<LevelChain>), DrawError> {
    let base = image_use.handle.pixels();
    let levels = image_use.key.levels;
    let places = levels.places(base.extent())?;
    let reach = |edge: fn(&LevelPlace) -> u32| places.iter().map(edge).max().unwrap_or(0);
    let size = texture_size(
        reach(|place| place.left + place.extent.width()),
        reach(|place| place.top + place.extent.height()),
    )
    .ok_or(WebGpuDrawError::too_large(CountedValue::PixelCoordinate))?;
    let image = TargetTexture::new(
        device,
        TextureDescription {
            format: WORKING_FORMAT,
            size,
            uses: image_uses(levels),
        },
    )?;
    let base_size = [base.extent().width(), base.extent().height()];
    let (staged_texels, texels) = (staged
        .reserve_texels(texel_staging(WORKING_FORMAT)?, base_size))
    .map_err(WebGpuDrawError::from)?;
    base.write_f16_texels(texels)?;
    if let Some(region) = places
        .first()
        .and_then(|place| texel_region(&place.range()))
    {
        writes.push(ImageWrite {
            key: image_use.key,
            texels: TexelUpload::of(region, staged_texels)?,
        });
    }
    let chain = (places.len() > 1).then_some(LevelChain { places });
    Ok((image, chain))
}

impl UploadedImages {
    pub(crate) fn prepare(
        &mut self,
        device: &Arc<WebGpuDevice>,
        held: &HeldImages<TargetTexture>,
        uses: &[ImageUse],
        staged: &mut StagedBytes,
    ) -> Result<FrameImages, DrawError> {
        let mut writes = Vec::new();
        let planned = (self.planned).prepare(held, uses, |image_use| {
            upload(device, image_use, staged, &mut writes)
        })?;
        Ok(FrameImages { planned, writes })
    }

    pub(crate) fn publish(&mut self, frame: &FrameImages) {
        self.planned.publish(&frame.planned);
    }
}

impl FrameImages {
    pub(crate) fn images(&self) -> impl Iterator<Item = (&ImageKey, &Arc<TargetTexture>)> {
        self.planned.images()
    }

    pub(crate) fn image(&self, key: ImageKey) -> Result<&TargetTexture, WebGpuDrawError> {
        Ok(self.planned.image(key)?)
    }

    pub(crate) fn prepare_writes<'frame>(
        &'frame self,
        staged: &'frame StagedBytes,
    ) -> Result<Vec<TextureWrite<'frame>>, WebGpuDrawError> {
        (self.writes.iter())
            .map(|write| (write.texels).prepare_into(&self.image(write.key)?.texture, staged))
            .collect()
    }

    pub(crate) fn generated_levels(
        &self,
        device: &Arc<WebGpuDevice>,
    ) -> Result<Vec<GeneratedLevels<'_>>, WebGpuDrawError> {
        (self.planned.generations())
            .filter_map(|(image, chain)| {
                let (&base, halved) = chain.places.split_first()?;
                Some(GeneratedLevels::new(device, image, base, halved))
            })
            .collect()
    }
}

impl<'frame> GeneratedLevels<'frame> {
    fn new(
        device: &Arc<WebGpuDevice>,
        image: &'frame TargetTexture,
        base: LevelPlace,
        halved: &[LevelPlace],
    ) -> Result<Self, WebGpuDrawError> {
        let levels = (halved.iter())
            .map(|&place| {
                let description = TextureDescription {
                    format: LEVEL_FORMAT,
                    size: place_size(place)?,
                    uses: TextureUses::new([TextureUse::RenderAttachment, TextureUse::Sampled]),
                };
                Ok(HalvedLevel {
                    place,
                    target: TargetTexture::new(device, description)?,
                })
            })
            .collect::<Result<_, WebGpuDrawError>>()?;
        Ok(Self {
            image,
            base,
            levels,
        })
    }

    pub(crate) fn plan(
        &'frame self,
        planner: &mut PassPlanner<'frame>,
    ) -> Result<(), WebGpuDrawError> {
        let mut source = (&self.image.view, self.base);
        for level in &self.levels {
            let (source_view, source_place) = source;
            let own = level.in_own_image();
            let whole_level = TexelRegion {
                origin: TexelOrigin::default(),
                size: level.target.texture.size(),
            };
            let halve = planner.cover(
                PipelineKey::HalveLevel,
                DrawBindings::single_source(source_view),
                &source_place.constants_into(own),
                whole_level,
            )?;
            planner.render(
                &level.target.view,
                ColorLoad::Clear(TRANSPARENT),
                vec![halve],
            );
            source = (&level.target.view, own);
        }
        let placed = (self.levels.iter())
            .map(|level| {
                let placed_region = TexelRegion {
                    origin: TexelOrigin {
                        x: level.place.left,
                        y: level.place.top,
                    },
                    size: level.target.texture.size(),
                };
                planner.cover(
                    PipelineKey::PlaceLevel,
                    DrawBindings::single_source(&level.target.view),
                    &level.in_own_image().constants_into(level.place),
                    placed_region,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !placed.is_empty() {
            planner.render(&self.image.view, ColorLoad::Keep, placed);
        }
        Ok(())
    }
}

impl HalvedLevel {
    const fn in_own_image(&self) -> LevelPlace {
        LevelPlace {
            left: 0,
            top: 0,
            extent: self.place.extent,
        }
    }
}

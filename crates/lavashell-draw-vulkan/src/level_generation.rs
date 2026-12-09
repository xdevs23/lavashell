// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::pipelines::{LEVEL_FORMAT, PipelineKey, Pipelines, SINGLE_IMAGE_BINDING};
use crate::recorder::{covering, rect_of};
use crate::sampled_state::SAMPLED;
use crate::staged_uploads::StagedCopy;
use crate::surface_state::created;
use crate::uploaded_images::LevelPlace;
use ash::vk;
use lavashell_draw::{DrawError, PixelRange, WorkingImage};
use lavashell_draw_shaders::records::LevelConstants;
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    Buffer, BufferDescription, BufferMemoryKind, BufferUse, BufferUses, Commands, DescriptorPool,
    DescriptorSet, Device, Framebuffer, Image, ImageDescription, ImageView, Recorded, Recording,
    ResidentImage, SampledLayout, ShaderStage, Submitted,
};
use std::num::{NonZeroU32, NonZeroU64};
use std::ops::Add;
use std::sync::Arc;

struct HalvedLevel {
    place: LevelPlace,
    framebuffer: Arc<Framebuffer>,
}

pub(crate) struct LevelGeneration {
    atlas: Arc<Framebuffer>,
    staging: Arc<Buffer>,
    staged_bytes: usize,
    staged_base: StagedCopy,
    base: LevelPlace,
    levels: Vec<HalvedLevel>,
    level_row: PixelRange,
}

pub(crate) struct GeneratedLevels {
    submitted: Submitted,
    recorded: RecordedPasses,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct RecordedPasses {
    pub(crate) passes: usize,
    pub(crate) draws: usize,
}

impl Add for RecordedPasses {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            passes: self.passes + other.passes,
            draws: self.draws + other.draws,
        }
    }
}

impl HalvedLevel {
    fn new(
        device: &Arc<Device>,
        pipelines: &Pipelines,
        place: LevelPlace,
    ) -> Result<Self, VulkanDrawError> {
        let image = created(Image::new(
            device,
            &ImageDescription {
                format: LEVEL_FORMAT.format(),
                extent: place.extent_2d(),
                usage: vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            },
        ))?;
        let view = created(ImageView::new(&image))?;
        Ok(Self {
            place,
            framebuffer: created(Framebuffer::new(&pipelines.shapes().level_pass, &view))?,
        })
    }

    fn image(&self) -> &Arc<Image> {
        self.framebuffer.view().image()
    }

    const fn in_own_image(&self) -> LevelPlace {
        LevelPlace {
            left: 0,
            top: 0,
            extent: self.place.extent,
        }
    }
}

impl LevelPlace {
    const fn extent_2d(self) -> vk::Extent2D {
        vk::Extent2D {
            width: self.extent.width(),
            height: self.extent.height(),
        }
    }

    const fn range(self) -> PixelRange {
        PixelRange {
            columns: self.left..self.left + self.extent.width(),
            rows: self.top..self.top + self.extent.height(),
        }
    }

    const fn constants_into(self, destination: Self) -> LevelConstants {
        LevelConstants {
            source_offset: [self.left, self.top],
            source_size: [self.extent.width(), self.extent.height()],
            destination_offset: [destination.left, destination.top],
            destination_size: [destination.extent.width(), destination.extent.height()],
        }
    }
}

impl LevelGeneration {
    pub(crate) fn new(
        device: &Arc<Device>,
        pipelines: &Pipelines,
        atlas: &Arc<ImageView>,
        places: &[LevelPlace],
        pixels: &WorkingImage,
    ) -> Result<Option<Self>, DrawError> {
        let Some((&base, halved)) = places.split_first() else {
            return Ok(None);
        };
        let ranges: Vec<_> = halved.iter().map(|place| place.range()).collect();
        let Some(level_row) = covering(&ranges) else {
            return Ok(None);
        };
        let Some(region) = base.copy_region() else {
            return Ok(None);
        };
        let mut texels = vec![[0; 4]; pixels.pixels().len()];
        pixels.write_f16_texels(&mut texels)?;
        let bytes: &[u8] = bytemuck::cast_slice(&texels);
        let staging = staging_of(device, bytes)?;
        Ok(Some(Self {
            atlas: created(Framebuffer::new(&pipelines.shapes().working.loading, atlas))?,
            staged_base: StagedCopy {
                image: Arc::clone(atlas.image()),
                offset: 0,
                region,
            },
            staging,
            staged_bytes: bytes.len(),
            base,
            levels: (halved.iter())
                .map(|&place| HalvedLevel::new(device, pipelines, place))
                .collect::<Result<_, _>>()?,
            level_row,
        }))
    }

    pub(crate) const fn staged_bytes(&self) -> usize {
        self.staged_bytes
    }

    fn sampled_sets(
        &self,
        pipelines: &Pipelines,
    ) -> Result<Vec<Arc<DescriptorSet>>, VulkanDrawError> {
        let bind = VulkanDrawError::at::<lavashell_vulkan::Error>(BackendStep::BindFrameData);
        let views = std::iter::once(self.atlas.view())
            .chain(self.levels.iter().map(|level| level.framebuffer.view()));
        let count = u32::try_from(self.levels.len() + 1)
            .map_err(VulkanDrawError::range(CountedValue::DescriptorSets))?;
        let count = NonZeroU32::new(count).ok_or(VulkanDrawError::TooLarge {
            value: CountedValue::DescriptorSets,
        })?;
        let layout = &pipelines.shapes().sets.single_image;
        let pool = DescriptorPool::new(layout, count).map_err(|failure| bind(failure.into()))?;
        views
            .map(|view| {
                let mut set = (pool.allocate()).map_err(|failure| bind(failure.into()))?;
                (set.write_sampled_image(
                    SINGLE_IMAGE_BINDING,
                    view,
                    SampledLayout::ShaderReadOnly,
                ))
                .map_err(&bind)?;
                Ok(Arc::new(set))
            })
            .collect()
    }

    fn record(
        &self,
        recording: &mut Recording,
        pipelines: &Pipelines,
    ) -> Result<RecordedPasses, VulkanDrawError> {
        let record = VulkanDrawError::at(BackendStep::GenerateImageLevels);
        (self.staged_base.record(recording, &self.staging)).map_err(&record)?;
        let sets = self.sampled_sets(pipelines)?;
        let halve = pipelines.pipeline(PipelineKey::HalveLevel)?;
        let mut source = (self.atlas.view().image(), self.base);
        for (level, set) in self.levels.iter().zip(&sets) {
            let (source_image, source_place) = source;
            (recording.transition(source_image, SAMPLED)).map_err(&record)?;
            let drawn = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
            (recording.discard(level.image(), drawn)).map_err(&record)?;
            let constants = source_place.constants_into(level.in_own_image());
            (recording.record_render_pass(&level.framebuffer, |pass| {
                pass.bind_pipeline(halve)?;
                pass.bind_descriptor_sets(&[set])?;
                pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
                pass.draw(3, 1, 0)
            }))
            .map_err(&record)?;
            source = (level.image(), level.in_own_image());
        }
        for level in &self.levels {
            (recording.transition(level.image(), SAMPLED)).map_err(&record)?;
        }
        let place = pipelines.pipeline(PipelineKey::PlaceLevel)?;
        let placed = (self.levels.iter())
            .zip(sets.iter().skip(1))
            .map(|(level, set)| {
                let constants = level.in_own_image().constants_into(level.place);
                Ok((rect_of(&level.place.range())?, set, constants))
            })
            .collect::<Result<Vec<_>, VulkanDrawError>>()?;
        let area = (self.atlas.aligned_area(rect_of(&self.level_row)?)).map_err(&record)?;
        (recording.record_render_pass_over(&self.atlas, area, |pass| {
            pass.bind_pipeline(place)?;
            for (scissor, set, constants) in &placed {
                pass.set_scissor(*scissor)?;
                pass.bind_descriptor_sets(&[set])?;
                pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(constants))?;
                pass.draw(3, 1, 0)?;
            }
            Ok(())
        }))
        .map_err(&record)?;
        (recording.transition(self.atlas.view().image(), SAMPLED)).map_err(record)?;
        Ok(RecordedPasses {
            passes: self.levels.len() + 1,
            draws: self.levels.len() * 2,
        })
    }
}

impl GeneratedLevels {
    pub(crate) fn submit(
        device: &Arc<Device>,
        pipelines: &Pipelines,
        generations: &[(&ResidentImage, &LevelGeneration)],
    ) -> Result<Option<Self>, VulkanDrawError> {
        if generations.is_empty() {
            return Ok(None);
        }
        let generate = VulkanDrawError::at(BackendStep::GenerateImageLevels);
        let mut recording = (Commands::new(device))
            .and_then(Commands::record)
            .map_err(&generate)?;
        let mut recorded = RecordedPasses::default();
        for &(resident, generation) in generations {
            (recording.track_resident(resident)).map_err(&generate)?;
            recorded = recorded + generation.record(&mut recording, pipelines)?;
        }
        let submitted = (recording.finish())
            .and_then(Recorded::submit)
            .map_err(generate)?;
        Ok(Some(Self {
            submitted,
            recorded,
        }))
    }

    pub(crate) const fn recorded(&self) -> RecordedPasses {
        self.recorded
    }

    pub(crate) fn release(self) -> Result<(), lavashell_vulkan::Error> {
        let _commands_of_a_finished_generation = self.submitted.reclaim()?;
        Ok(())
    }
}

fn staging_of(device: &Arc<Device>, bytes: &[u8]) -> Result<Arc<Buffer>, VulkanDrawError> {
    let upload = VulkanDrawError::at(BackendStep::UploadFrameData);
    let size = (u64::try_from(bytes.len()).ok())
        .and_then(NonZeroU64::new)
        .ok_or(VulkanDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        })?;
    let description = BufferDescription {
        size,
        uses: BufferUses::new([BufferUse::TransferSource]),
        memory: BufferMemoryKind::HostUpload,
    };
    let staging = Buffer::new(device, description).map_err(&upload)?;
    staging.write(0, bytes).map_err(upload)?;
    Ok(staging)
}

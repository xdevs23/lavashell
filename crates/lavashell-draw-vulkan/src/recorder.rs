// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::frame_slots::FrameBindings;
use crate::pipelines::{DESTINATION_BINDING, LAYER_BINDING, Pipelines};
use crate::programs::BlurStep;
use crate::records::{BlurConstants, DrawConstants};
use crate::shader_codes::ShaderCode;
use crate::steps::{BlurJob, DrawRun, PassClear, Step};
use crate::surface_state::{ScratchPair, SurfaceImages, TargetImage};
use crate::texture_sets::TextureSet;
use ash::vk;
use lavashell_draw::PixelRange;
use lavashell_vulkan::{
    CopyExtent, CopyRegion, DescriptorSet, GraphicsPipeline, ImageState, ImageView, QueueFamily,
    Recording, SampledLayout, ShaderStage,
};
use std::num::NonZeroU32;
use std::sync::Arc;

pub(crate) struct Recorder<'frame> {
    pub(crate) recording: &'frame mut Recording,
    pub(crate) pipelines: &'frame Pipelines,
    pub(crate) bindings: FrameBindings,
    pub(crate) targets: Vec<&'frame TargetImage>,
    pub(crate) images: &'frame SurfaceImages,
    pub(crate) valid: Vec<Option<PixelRange>>,
    pub(crate) extent: vk::Extent2D,
    pub(crate) passes: usize,
    pub(crate) draws: usize,
}

struct Layer {
    view: Arc<ImageView>,
    offset: [i32; 2],
    valid: [i32; 4],
}

struct BlurSource {
    view: Arc<ImageView>,
    origin: [i32; 2],
    size: [u32; 2],
    valid: [i32; 4],
}

struct PreparedDraw {
    pipeline: Arc<GraphicsPipeline>,
    sets: Vec<Arc<DescriptorSet>>,
    constants: DrawConstants,
    instances: std::ops::Range<u32>,
}

const SAMPLED: ImageState = ImageState::new(
    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    QueueFamily::Device,
);

fn signed(value: u32) -> Result<i32, VulkanDrawError> {
    i32::try_from(value).map_err(VulkanDrawError::range(CountedValue::PixelCoordinate))
}

fn valid_bounds(valid: Option<&PixelRange>) -> Result<[i32; 4], VulkanDrawError> {
    valid.map_or(Ok([0; 4]), |range| {
        Ok([
            signed(range.columns.start)?,
            signed(range.rows.start)?,
            signed(range.columns.end)?,
            signed(range.rows.end)?,
        ])
    })
}

fn viewport_length(value: u32) -> Result<f32, VulkanDrawError> {
    let narrowed =
        u16::try_from(value).map_err(VulkanDrawError::range(CountedValue::PixelCoordinate))?;
    Ok(f32::from(narrowed))
}

pub(crate) fn copy_region(range: &PixelRange) -> Option<CopyRegion> {
    let length =
        |range: &std::ops::Range<u32>| NonZeroU32::new(range.end.checked_sub(range.start)?);
    Some(CopyRegion {
        x: range.columns.start,
        y: range.rows.start,
        extent: CopyExtent {
            width: length(&range.columns)?,
            height: length(&range.rows)?,
        },
    })
}

fn rect_of(range: &PixelRange) -> Result<vk::Rect2D, VulkanDrawError> {
    Ok(vk::Rect2D {
        offset: vk::Offset2D {
            x: signed(range.columns.start)?,
            y: signed(range.rows.start)?,
        },
        extent: vk::Extent2D {
            width: range.columns.end.saturating_sub(range.columns.start),
            height: range.rows.end.saturating_sub(range.rows.start),
        },
    })
}

impl Recorder<'_> {
    fn recorded<T>(result: Result<T, lavashell_vulkan::Error>) -> Result<T, VulkanDrawError> {
        result.map_err(VulkanDrawError::at(BackendStep::RecordFrame))
    }

    pub(crate) fn record(&mut self, step: &Step) -> Result<(), VulkanDrawError> {
        match step {
            Step::Geometry {
                target,
                clear,
                runs,
            } => self.geometry(*target, clear.as_ref(), runs),
            Step::Backdrop {
                target, blur, run, ..
            } => {
                self.copy_for_reading(*target, &blur.read)?;
                let copy = Arc::clone(self.images.copy());
                let valid = valid_bounds(self.valid[*target].as_ref())?;
                let layer = self.blur(&copy, valid, blur)?;
                let prepared = self.prepare(run, Some(&layer))?;
                self.render(*target, &[prepared], None)
            }
            Step::Composite {
                source,
                destination,
                blur,
                run,
                ..
            } => {
                let image = self.targets[*source];
                Self::recorded(self.recording.transition(image.image(), SAMPLED))?;
                let view = Arc::clone(image.view());
                let valid = valid_bounds(self.valid[*source].as_ref())?;
                let layer = match blur {
                    Some(job) => self.blur(&view, valid, job)?,
                    None => Layer {
                        view,
                        offset: [0, 0],
                        valid,
                    },
                };
                if let Some(reads) = &run.reads {
                    self.copy_for_reading(*destination, reads)?;
                }
                let prepared = self.prepare(run, Some(&layer))?;
                self.render(*destination, &[prepared], None)
            }
        }
    }

    fn geometry(
        &mut self,
        target: usize,
        clear: Option<&PassClear>,
        runs: &[DrawRun],
    ) -> Result<(), VulkanDrawError> {
        let mut clear = clear;
        if let Some(cleared) = clear {
            self.valid[target] = Some(cleared.range.clone());
        }
        let mut pending = Vec::new();
        for run in runs {
            if let Some(reads) = &run.reads {
                if !pending.is_empty() || clear.is_some() {
                    self.render(target, &pending, clear.take())?;
                    pending.clear();
                }
                self.copy_for_reading(target, reads)?;
                let prepared = self.prepare(run, None)?;
                self.render(target, &[prepared], None)?;
            } else {
                pending.push(self.prepare(run, None)?);
            }
        }
        if pending.is_empty() && clear.is_none() {
            return Ok(());
        }
        self.render(target, &pending, clear)
    }

    fn copy_for_reading(
        &mut self,
        target: usize,
        read: &PixelRange,
    ) -> Result<(), VulkanDrawError> {
        let copy = self.images.copy().image();
        if let Some(region) = copy_region(read) {
            Self::recorded(
                self.recording
                    .copy_image(self.targets[target].image(), copy, region),
            )?;
        }
        Self::recorded(self.recording.transition(copy, SAMPLED))
    }

    fn texture_set(
        &self,
        run: &DrawRun,
        layer: Option<&Layer>,
    ) -> Result<Option<Arc<DescriptorSet>>, VulkanDrawError> {
        let Some(textures) = TextureSet::of(run.brushing, run.route) else {
            return Ok(None);
        };
        let bind = VulkanDrawError::at(BackendStep::BindFrameData);
        let mut set = self.bindings.pools.textures[textures]
            .allocate()
            .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
        if let Some(layer) = layer {
            set.write_sampled_image(LAYER_BINDING, &layer.view, SampledLayout::ShaderReadOnly)
                .map_err(&bind)?;
        }
        if run.route.reads_destination() {
            set.write_sampled_image(
                DESTINATION_BINDING,
                self.images.copy(),
                SampledLayout::ShaderReadOnly,
            )
            .map_err(bind)?;
        }
        Ok(Some(Arc::new(set)))
    }

    fn prepare(
        &self,
        run: &DrawRun,
        layer: Option<&Layer>,
    ) -> Result<PreparedDraw, VulkanDrawError> {
        let sets = std::iter::once(Arc::clone(&self.bindings.frame_set))
            .chain(self.texture_set(run, layer)?)
            .collect();
        let (offset, [min_x, min_y, max_x, max_y]) =
            layer.map_or(([0; 2], [0; 4]), |layer| (layer.offset, layer.valid));
        Ok(PreparedDraw {
            pipeline: Arc::clone(self.pipelines.draw(run.brushing, run.mode)),
            sets,
            constants: DrawConstants {
                viewport: [
                    viewport_length(self.extent.width)?,
                    viewport_length(self.extent.height)?,
                ],
                blend: run.mode.code(),
                layer_offset_alignment: 0,
                layer_offset: offset,
                layer_valid_min: [min_x, min_y],
                layer_valid_max: [max_x, max_y],
            },
            instances: run.instances.clone(),
        })
    }

    fn render(
        &mut self,
        target: usize,
        draws: &[PreparedDraw],
        clear: Option<&PassClear>,
    ) -> Result<(), VulkanDrawError> {
        self.passes += 1;
        self.draws += draws.len();
        let image = self.targets[target];
        let whole = PixelRange {
            columns: 0..self.extent.width,
            rows: 0..self.extent.height,
        };
        let partial_clear = clear
            .filter(|clear| clear.range != whole)
            .map(|clear| Ok::<_, VulkanDrawError>((clear.color, rect_of(&clear.range)?)))
            .transpose()?;
        let draw_all = |pass: &mut lavashell_vulkan::RenderPassRecording<'_>| {
            if let Some((color, rect)) = partial_clear {
                pass.clear_attachment(color, rect)?;
            }
            for draw in draws {
                pass.bind_pipeline(&draw.pipeline)?;
                let sets: Vec<&Arc<DescriptorSet>> = draw.sets.iter().collect();
                pass.bind_descriptor_sets(&sets)?;
                pass.push_constants(ShaderStage::Vertex, bytemuck::bytes_of(&draw.constants))?;
                let count = draw.instances.end - draw.instances.start;
                pass.draw(6, count, draw.instances.start)?;
            }
            Ok(())
        };
        Self::recorded(match clear.filter(|clear| clear.range == whole) {
            Some(clear) => {
                self.recording
                    .record_cleared_render_pass(image.clearing(), clear.color, draw_all)
            }
            None => self.recording.record_render_pass(image.loading(), draw_all),
        })
    }

    fn scratch(&self) -> Result<&ScratchPair, VulkanDrawError> {
        self.images
            .scratch()
            .ok_or(VulkanDrawError::BlurWithoutScratch)
    }

    fn blur(
        &mut self,
        view: &Arc<ImageView>,
        valid: [i32; 4],
        job: &BlurJob,
    ) -> Result<Layer, VulkanDrawError> {
        let read = &job.read;
        let origin = [signed(read.columns.start)?, signed(read.rows.start)?];
        let mut source = BlurSource {
            view: Arc::clone(view),
            origin,
            size: [
                read.columns.end.saturating_sub(read.columns.start),
                read.rows.end.saturating_sub(read.rows.start),
            ],
            valid,
        };
        let mut finer = Vec::new();
        let mut next = 0;
        for _level in 0..job.levels {
            finer.push(source.size);
            let rows = [source.size[0].div_ceil(2), source.size[1]];
            source = self.blur_pass(BlurStep::DownsampleRows, &source, rows, job, &mut next)?;
            let columns = [rows[0], rows[1].div_ceil(2)];
            source = self.blur_pass(
                BlurStep::DownsampleColumns,
                &source,
                columns,
                job,
                &mut next,
            )?;
        }
        let size = source.size;
        source = self.blur_pass(BlurStep::ConvolveRows, &source, size, job, &mut next)?;
        source = self.blur_pass(BlurStep::ConvolveColumns, &source, size, job, &mut next)?;
        for size in finer.into_iter().rev() {
            source = self.blur_pass(BlurStep::Upsample, &source, size, job, &mut next)?;
        }
        Self::recorded(self.recording.transition(source.view.image(), SAMPLED))?;
        Ok(Layer {
            view: source.view,
            offset: origin,
            valid: source.valid,
        })
    }

    fn blur_pass(
        &mut self,
        step: BlurStep,
        source: &BlurSource,
        size: [u32; 2],
        job: &BlurJob,
        next: &mut usize,
    ) -> Result<BlurSource, VulkanDrawError> {
        Self::recorded(self.recording.transition(source.view.image(), SAMPLED))?;
        let bind = VulkanDrawError::at(BackendStep::BindFrameData);
        let mut set = (self.bindings.pools.blur.allocate())
            .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
        set.write_sampled_image(0, &source.view, SampledLayout::ShaderReadOnly)
            .map_err(&bind)?;
        set.write_storage_buffer(1, &self.bindings.paints)
            .map_err(bind)?;
        let set = Arc::new(set);
        let [min_x, min_y, max_x, max_y] = source.valid;
        let constants = BlurConstants {
            source_offset: source.origin,
            source_size: [signed(source.size[0])?, signed(source.size[1])?],
            valid_min: [min_x, min_y],
            valid_max: [max_x, max_y],
            edge: job.edge.code(),
            first_weight: job.kernel_at,
            radius: job.radius,
            size_alignment: 0,
        };
        let target = Arc::clone(&self.scratch()?.targets()[*next]);
        *next = 1 - *next;
        let pipeline = self.pipelines.blur(step);
        let scissor = vk::Rect2D::default().extent(vk::Extent2D {
            width: size[0],
            height: size[1],
        });
        self.passes += 1;
        self.draws += 1;
        Self::recorded(self.recording.record_render_pass(&target, |pass| {
            pass.set_scissor(scissor)?;
            pass.bind_pipeline(pipeline)?;
            pass.bind_descriptor_sets(&[&set])?;
            pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
            pass.draw(3, 1, 0)
        }))?;
        Ok(BlurSource {
            view: Arc::clone(target.view()),
            origin: [0, 0],
            size,
            valid: [0, 0, signed(size[0])?, signed(size[1])?],
        })
    }
}

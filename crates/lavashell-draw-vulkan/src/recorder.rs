// SPDX-License-Identifier: GPL-3.0-only
use crate::draw::FrameExternals;
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::frame_slots::FrameBindings;
use crate::frame_texture_sets::{SampledImage, TextureLayout, TextureViews};
use crate::pipelines::{PipelineKey, Pipelines};
use crate::sampled_state::SAMPLED;
use crate::steps::{
    BlurJob, DrawRun, FadeBelow, GeometryRun, ImageTexture, PassClear, PassStart, ProgramSight,
    Step,
};
use crate::surface_state::{ScratchPair, SurfaceImages, TargetImage};
use crate::target_copy::CopyPass;
use crate::uploaded_images::FrameImages;
use ash::vk;
use lavashell_draw::{PixelRange, WorkingTargetId};
use lavashell_draw_shaders::BlurStep;
use lavashell_draw_shaders::records::{BlurConstants, DrawConstants};
use lavashell_draw_shaders::shader_codes::ShaderCode;
use lavashell_vulkan::{
    DescriptorSet, GraphicsPipeline, ImageView, Recording, SampledLayout, ShaderStage,
};
use std::sync::Arc;

mod valid_pixels;

pub(crate) use valid_pixels::ValidPixels;

pub(crate) struct Recorder<'frame> {
    pub(crate) recording: &'frame mut Recording,
    pub(crate) pipelines: &'frame Pipelines,
    pub(crate) bindings: FrameBindings,
    pub(crate) targets: Vec<&'frame TargetImage>,
    pub(crate) images: &'frame SurfaceImages,
    pub(crate) uploaded: &'frame FrameImages,
    pub(crate) externals: &'frame FrameExternals,
    pub(crate) valid: ValidPixels,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClearReach {
    Range,
    RenderArea,
}

struct PreparedDraw {
    pipeline: Arc<GraphicsPipeline>,
    sets: Vec<Arc<DescriptorSet>>,
    constants: DrawConstants,
    instances: std::ops::Range<u32>,
    writes: PixelRange,
    scissor: vk::Rect2D,
}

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

fn overlap(a: &PixelRange, b: &PixelRange) -> PixelRange {
    let within = |a: &std::ops::Range<u32>, b: &std::ops::Range<u32>| {
        let start = a.start.max(b.start);
        start..a.end.min(b.end).max(start)
    };
    PixelRange {
        columns: within(&a.columns, &b.columns),
        rows: within(&a.rows, &b.rows),
    }
}

fn is_empty(range: &PixelRange) -> bool {
    range.columns.is_empty() || range.rows.is_empty()
}

pub(crate) fn covering<'a>(ranges: impl IntoIterator<Item = &'a PixelRange>) -> Option<PixelRange> {
    let span =
        |a: &std::ops::Range<u32>, b: &std::ops::Range<u32>| a.start.min(b.start)..a.end.max(b.end);
    (ranges.into_iter())
        .filter(|range| !is_empty(range))
        .cloned()
        .reduce(|a, b| PixelRange {
            columns: span(&a.columns, &b.columns),
            rows: span(&a.rows, &b.rows),
        })
}

pub(crate) fn written_area(range: &PixelRange) -> Result<Option<vk::Rect2D>, VulkanDrawError> {
    covering([range]).as_ref().map(rect_of).transpose()
}

pub(crate) fn rect_of(range: &PixelRange) -> Result<vk::Rect2D, VulkanDrawError> {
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

impl<'frame> Recorder<'frame> {
    fn recorded<T>(result: Result<T, lavashell_vulkan::Error>) -> Result<T, VulkanDrawError> {
        result.map_err(VulkanDrawError::at(BackendStep::RecordFrame))
    }

    pub(crate) fn record(&mut self, step: &Step) -> Result<(), VulkanDrawError> {
        match step {
            Step::Geometry {
                target,
                start,
                runs,
            } => self.geometry(*target, start.as_ref(), runs),
            Step::Backdrop {
                target,
                fades,
                blur,
                run,
                ..
            } => {
                let (seen, valid) = self.view_through_fades(*target, fades, &blur.read)?;
                let layer = self.blur(seen.view(), valid_bounds(valid.as_ref())?, blur)?;
                if let Some(reads) = &run.reads {
                    self.copy_for_reading(*target, reads)?;
                }
                let prepared = self.prepare(run, Some(&layer))?;
                self.render(*target, &[prepared], None)
            }
            Step::Composite {
                source,
                destination,
                filter,
                blur,
                run,
                ..
            } => {
                let image = match filter {
                    Some(filter) => self.filter(*source, filter)?,
                    None => self.targets[*source],
                };
                Self::recorded(self.recording.transition(image.image(), SAMPLED))?;
                let view = Arc::clone(image.view());
                let valid = valid_bounds(self.valid.of(*source))?;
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
        start: Option<&PassStart>,
        runs: &[GeometryRun],
    ) -> Result<(), VulkanDrawError> {
        let mut clear = None;
        match start {
            Some(PassStart::Clear(cleared)) => {
                self.valid.start(target, &cleared.range);
                clear = Some((cleared, ClearReach::of(target)));
            }
            Some(PassStart::OverHostPixels(cleared)) => {
                self.valid.start(target, &cleared.range);
            }
            Some(PassStart::CopyOf { source, range }) => {
                let copied_start = self.valid.start_from_copy(*source, target, range);
                if let Some(cleared) = copied_start.cleared {
                    let transparent = PassClear {
                        color: [0.0; 4],
                        range: cleared,
                    };
                    self.render(target, &[], Some((&transparent, ClearReach::of(target))))?;
                }
                if let Some(copied) = &copied_start.copied {
                    self.copy_range(self.targets[*source], self.targets[target], copied)?;
                }
            }
            None => {}
        }
        let mut pending = Vec::new();
        for run in runs {
            let (input, runs) = match run {
                GeometryRun::Draw(run) if run.reads.is_none() => {
                    pending.push(self.prepare(run, None)?);
                    continue;
                }
                GeometryRun::Draw(run) => {
                    self.flush(target, &mut pending, &mut clear)?;
                    (None, std::slice::from_ref(run))
                }
                GeometryRun::Program { sight, runs } => {
                    self.flush(target, &mut pending, &mut clear)?;
                    (Some(self.sight(target, sight)?), runs.as_slice())
                }
            };
            for run in runs {
                if let Some(reads) = &run.reads {
                    self.copy_for_reading(target, reads)?;
                }
                let prepared = self.prepare(run, input.as_ref())?;
                self.render(target, &[prepared], None)?;
            }
        }
        self.flush(target, &mut pending, &mut clear)
    }

    fn flush(
        &mut self,
        target: usize,
        pending: &mut Vec<PreparedDraw>,
        clear: &mut Option<(&PassClear, ClearReach)>,
    ) -> Result<(), VulkanDrawError> {
        if pending.is_empty() && clear.is_none() {
            return Ok(());
        }
        self.render(target, pending, clear.take())?;
        pending.clear();
        Ok(())
    }

    fn copy_range(
        &mut self,
        source: &TargetImage,
        destination: &TargetImage,
        range: &PixelRange,
    ) -> Result<(), VulkanDrawError> {
        let Some(area) = written_area(range)? else {
            return Ok(());
        };
        let mut copy = CopyPass {
            pipeline: self.pipelines.pipeline(PipelineKey::Copy)?,
            sets: &mut self.bindings.textures,
        };
        self.passes += 1;
        self.draws += 1;
        copy.record(self.recording, source, destination, area)
    }

    fn view_for_reading(&self) -> Result<&'frame TargetImage, VulkanDrawError> {
        let images = self.images;
        images
            .fade_views()
            .next()
            .ok_or(VulkanDrawError::ReadWithoutView)
    }

    fn sight(&mut self, target: usize, sight: &ProgramSight) -> Result<Layer, VulkanDrawError> {
        let (seen, valid) = self.view_through_fades(target, &sight.fades, &sight.read)?;
        let valid = valid_bounds(valid.as_ref())?;
        if let Some(blur) = &sight.blur {
            let blurred = self.blur(seen.view(), valid, &blur.job)?;
            if let Some(reads) = &blur.blurred_over.reads {
                self.copy_image_for_reading(seen, reads)?;
            }
            let prepared = self.prepare(&blur.blurred_over, Some(&blurred))?;
            self.render_into(seen, &[prepared], None)?;
        }
        Self::recorded(self.recording.transition(seen.image(), SAMPLED))?;
        Ok(Layer {
            view: Arc::clone(seen.view()),
            offset: [0, 0],
            valid,
        })
    }

    fn filter(
        &mut self,
        source: usize,
        run: &DrawRun,
    ) -> Result<&'frame TargetImage, VulkanDrawError> {
        let filtered = self.view_for_reading()?;
        let layer = self.targets[source];
        let valid = self.valid.of(source).cloned();
        if let Some(valid) = &valid {
            self.copy_range(layer, filtered, valid)?;
        }
        Self::recorded(self.recording.transition(layer.image(), SAMPLED))?;
        if let Some(reads) = &run.reads {
            self.copy_image_for_reading(filtered, reads)?;
        }
        let input = Layer {
            view: Arc::clone(layer.view()),
            offset: [0, 0],
            valid: valid_bounds(valid.as_ref())?,
        };
        let prepared = self.prepare(run, Some(&input))?;
        self.render_into(filtered, &[prepared], None)?;
        Ok(filtered)
    }

    fn copy_for_reading(
        &mut self,
        target: usize,
        read: &PixelRange,
    ) -> Result<(), VulkanDrawError> {
        self.copy_image_for_reading(self.targets[target], read)
    }

    fn copy_image_for_reading(
        &mut self,
        image: &TargetImage,
        read: &PixelRange,
    ) -> Result<(), VulkanDrawError> {
        let copy = self.images.copy()?;
        self.copy_range(image, copy, read)?;
        Self::recorded(self.recording.transition(copy.image(), SAMPLED))
    }

    fn view_through_fades(
        &mut self,
        target: usize,
        fades: &[FadeBelow],
        read: &PixelRange,
    ) -> Result<(&'frame TargetImage, Option<PixelRange>), VulkanDrawError> {
        let images = self.images;
        let mut views = images.fade_views().cycle();
        let mut next_view = || views.next().ok_or(VulkanDrawError::ReadWithoutView);
        let layer = self.targets[target];
        if fades.is_empty() {
            let seen = next_view()?;
            self.copy_range(layer, seen, read)?;
            return Ok((seen, self.valid.within(target, read)));
        }
        let (mut seen, mut seen_valid) = (layer, valid_bounds(self.valid.of(target))?);
        for fade in fades {
            let view = next_view()?;
            self.copy_range(self.targets[fade.below], view, read)?;
            Self::recorded(self.recording.transition(seen.image(), SAMPLED))?;
            if let Some(reads) = &fade.mix.reads {
                self.copy_image_for_reading(view, reads)?;
            }
            let mixed = Layer {
                view: Arc::clone(seen.view()),
                offset: [0, 0],
                valid: seen_valid,
            };
            let prepared = self.prepare(&fade.mix, Some(&mixed))?;
            self.render_into(view, &[prepared], None)?;
            seen = view;
            seen_valid = valid_bounds(Some(read))?;
        }
        Ok((seen, Some(read.clone())))
    }

    fn texture_set(
        &mut self,
        run: &DrawRun,
        layer: Option<&Layer>,
    ) -> Result<Option<Arc<DescriptorSet>>, VulkanDrawError> {
        let Some(layout) = TextureLayout::of(run) else {
            return Ok(None);
        };
        let (images, uploaded, externals) = (self.images, self.uploaded, self.externals);
        let mask = (run.mask)
            .map(|page| images.glyphs().view(page))
            .transpose()?;
        let image = match &run.image {
            Some(ImageTexture::Uploaded(image)) => {
                Some(SampledImage::Uploaded(uploaded.view(*image)?))
            }
            Some(ImageTexture::External { image, .. }) => {
                let bound = (externals.get(image)).ok_or_else(|| {
                    VulkanDrawError::ExternalImageNotHeld {
                        image: image.clone(),
                    }
                })?;
                Some(SampledImage::External(bound.view()))
            }
            None => None,
        };
        let destination = (run.route.reads_destination())
            .then(|| images.copy().map(TargetImage::view))
            .transpose()?;
        let views = TextureViews {
            layer: (layer.filter(|_| run.shading.samples_a_layer())).map(|layer| &layer.view),
            mask,
            image,
            destination,
        };
        self.bindings.textures.set(layout, &views).map(Some)
    }

    fn prepare(
        &mut self,
        run: &DrawRun,
        layer: Option<&Layer>,
    ) -> Result<PreparedDraw, VulkanDrawError> {
        let sets = std::iter::once(Arc::clone(&self.bindings.frame_set))
            .chain(self.texture_set(run, layer)?)
            .collect();
        let (offset, [min_x, min_y, max_x, max_y]) =
            layer.map_or(([0; 2], [0; 4]), |layer| (layer.offset, layer.valid));
        Ok(PreparedDraw {
            pipeline: Arc::clone(self.pipelines.run(run.shading, run.route)?),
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
                alignment_padding: [0; 2],
            },
            instances: run.instances.clone(),
            writes: run.scissor.clone(),
            scissor: rect_of(&run.scissor)?,
        })
    }

    fn render(
        &mut self,
        target: usize,
        draws: &[PreparedDraw],
        clear: Option<(&PassClear, ClearReach)>,
    ) -> Result<(), VulkanDrawError> {
        self.render_into(self.targets[target], draws, clear)
    }

    fn render_into(
        &mut self,
        image: &TargetImage,
        draws: &[PreparedDraw],
        clear: Option<(&PassClear, ClearReach)>,
    ) -> Result<(), VulkanDrawError> {
        let whole = PixelRange {
            columns: 0..self.extent.width,
            rows: 0..self.extent.height,
        };
        let cleared = clear.map(|(clear, _reach)| &clear.range);
        let written = cleared
            .into_iter()
            .chain(draws.iter().map(|draw| &draw.writes));
        let Some(area) = covering(written) else {
            return Ok(());
        };
        let area = rect_of(&area)?;
        self.passes += 1;
        self.draws += draws.len();
        let (cleared_area, attachment_clear) = match clear {
            Some((clear, reach)) if reach == ClearReach::RenderArea || clear.range == whole => {
                (Some(clear.color), None)
            }
            Some((clear, _reach)) if !is_empty(&clear.range) => {
                (None, Some((clear.color, rect_of(&clear.range)?)))
            }
            Some(_) | None => (None, None),
        };
        let draw_all = |pass: &mut lavashell_vulkan::RenderPassRecording<'_>| {
            if let Some((color, rect)) = attachment_clear {
                pass.clear_attachment(color, rect)?;
            }
            for draw in draws {
                pass.set_scissor(draw.scissor)?;
                pass.bind_pipeline(&draw.pipeline)?;
                let sets: Vec<&Arc<DescriptorSet>> = draw.sets.iter().collect();
                pass.bind_descriptor_sets(&sets)?;
                pass.push_constants(ShaderStage::Vertex, bytemuck::bytes_of(&draw.constants))?;
                let count = draw.instances.end - draw.instances.start;
                pass.draw(6, count, draw.instances.start)?;
            }
            Ok(())
        };
        Self::recorded(if let Some(color) = cleared_area {
            let clearing = image.clearing();
            let area = Self::recorded(clearing.aligned_area(area))?;
            (self.recording).record_cleared_render_pass_over(clearing, area, color, draw_all)
        } else {
            let loading = image.loading();
            let area = Self::recorded(loading.aligned_area(area))?;
            (self.recording).record_render_pass_over(loading, area, draw_all)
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
        let mut set = self.bindings.blur.allocate()?;
        set.write_sampled_image(0, &source.view, SampledLayout::ShaderReadOnly)
            .map_err(&bind)?;
        set.write_storage_buffer(1, &self.bindings.words)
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
        let target = Arc::clone(self.scratch()?.targets()[*next].framebuffer());
        *next = 1 - *next;
        let pipeline = self.pipelines.pipeline(PipelineKey::Blur(step))?;
        let written = PixelRange {
            columns: 0..size[0],
            rows: 0..size[1],
        };
        if let Some(area) = written_area(&written)? {
            let area = Self::recorded(target.aligned_area(area))?;
            self.passes += 1;
            self.draws += 1;
            Self::recorded(
                self.recording
                    .record_render_pass_over(&target, area, |pass| {
                        pass.bind_pipeline(pipeline)?;
                        pass.bind_descriptor_sets(&[&set])?;
                        pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
                        pass.draw(3, 1, 0)
                    }),
            )?;
        }
        Ok(BlurSource {
            view: Arc::clone(target.view()),
            origin: [0, 0],
            size,
            valid: [0, 0, signed(size[0])?, signed(size[1])?],
        })
    }
}

impl ClearReach {
    const fn of(target: usize) -> Self {
        if target == WorkingTargetId::ROOT.slot() {
            Self::Range
        } else {
            Self::RenderArea
        }
    }
}

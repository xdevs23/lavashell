// SPDX-License-Identifier: GPL-3.0-only
mod blur;
mod recorder;

use crate::draw_clusters::{DrawCluster, DrawClusters};
use crate::error::GpuDrawError;
use crate::pass_constants::{SampledWindow, valid_bounds};
use crate::pixel_ranges::covers_no_pixels;
use crate::scratch_size::{ScratchShelves, plan_blur_batch};
use crate::steps::{
    BackdropBatch, BlurJob, DrawRun, FadeBelow, GeometryRun, PassClear, PassStart, ProgramSight,
    Step,
};
use crate::valid_pixels::ValidPixels;
use blur::record_blur_batch;
use lavashell_draw::{PixelExtent, PixelRange};
pub use recorder::{
    BlurDraw, CopyOutside, DrawInputs, PassLoad, RenderedPass, SampledLayer, ScratchSlot,
    StepRecorder, WorkingImages,
};
use recorder::{ClearPlan, ClearState, Pending};

const VIEWS_THAT_ALTERNATE: usize = 2;

pub struct StepWalker<Recorder: StepRecorder> {
    recorder: Recorder,
    images: WorkingImages<Recorder::Image>,
    valid: ValidPixels,
    whole: PixelRange,
}

#[must_use]
pub(crate) fn fade_views_needed<Sampling>(steps: &[Step<Sampling>]) -> usize {
    (steps.iter().map(Step::views_through_fades))
        .max()
        .unwrap_or(0)
        .min(VIEWS_THAT_ALTERNATE)
}

fn cluster_pass<Draw>(cluster: DrawCluster<Draw>) -> RenderedPass<Draw> {
    RenderedPass {
        load: PassLoad::Keep,
        draws: cluster.items,
        written: cluster.written,
    }
}

fn window(valid: Option<&PixelRange>) -> Result<SampledWindow, GpuDrawError> {
    Ok(SampledWindow {
        offset: [0, 0],
        source_origin: [0, 0],
        valid: valid_bounds(valid)?,
        upsample: None,
    })
}

impl<Recorder: StepRecorder> StepWalker<Recorder> {
    pub fn new(
        recorder: Recorder,
        images: WorkingImages<Recorder::Image>,
        extent: PixelExtent,
    ) -> Self {
        Self {
            recorder,
            valid: ValidPixels::none(images.targets.len()),
            images,
            whole: extent.pixel_range(),
        }
    }

    pub const fn recorder(&mut self) -> &mut Recorder {
        &mut self.recorder
    }

    pub fn record(&mut self, step: &Step<Recorder::Sampling>) -> Result<(), Recorder::Error> {
        match step {
            Step::Geometry {
                target,
                start,
                runs,
            } => self.geometry(*target, start.as_ref(), runs),
            Step::Backdrop {
                target,
                fades,
                blurs,
                following,
            } => self.backdrop(*target, fades, blurs, following),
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
                    None => self.images.targets[*source],
                };
                let view = self.recorder.view_of(image);
                self.recorder.ready_to_sample(&view)?;
                let window = window(self.valid.of(*source))?;
                let layer = match blur {
                    Some(job) => self.blur(view, window.valid, job)?,
                    None => SampledLayer { view, window },
                };
                self.draw_over(self.images.targets[*destination], run, Some(&layer))
            }
        }
    }

    fn backdrop(
        &mut self,
        target: usize,
        fades: &[FadeBelow<Recorder::Sampling>],
        blurs: &BackdropBatch<Recorder::Sampling>,
        following: &[GeometryRun<Recorder::Sampling>],
    ) -> Result<(), Recorder::Error> {
        let image = self.images.targets[target];
        let surface = [self.whole.columns.end, self.whole.rows.end];
        let jobs: Vec<&BlurJob> = blurs.iter().map(|backdrop| &backdrop.blur).collect();
        if blurs.count() > 1
            && fades.is_empty()
            && blurs.iter().all(|backdrop| !backdrop.reads_destination())
            && let Some(shelves) = plan_blur_batch(&jobs, surface)
        {
            let seen = self.recorder.view_of(image);
            let first_valid = self.valid.within(target, &blurs.first.blur.read);
            let first = (&blurs.first.blur, valid_bounds(first_valid.as_ref())?);
            let more: Vec<(&BlurJob, [i32; 4])> = blurs
                .more
                .iter()
                .map(|backdrop| {
                    let valid = self.valid.within(target, &backdrop.blur.read);
                    Ok((&backdrop.blur, valid_bounds(valid.as_ref())?))
                })
                .collect::<Result<_, GpuDrawError>>()?;
            let batch = record_blur_batch(&mut self.recorder, seen, first, &more, &shelves)?;
            let mut clusters = DrawClusters::new();
            for (backdrop, window) in blurs
                .iter()
                .zip(std::iter::once(batch.first).chain(batch.more))
            {
                let mut draws = Vec::with_capacity(backdrop.runs.len());
                for run in &backdrop.runs {
                    if let Some(draw) = self.prepare_draw(run, Some((&batch.view, window)))? {
                        draws.push((draw, run.scissor.clone()));
                    }
                }
                if draws.len() > 1 {
                    clusters.seed_backdrop(backdrop.written.clone());
                }
                for (draw, scissor) in draws {
                    clusters.push_backdrop(draw, scissor);
                }
            }
            return self.record_clustered_runs(target, image, clusters, following);
        }
        let (last, earlier) = match blurs.more.split_last() {
            Some((last, middle)) => (last, Some((&blurs.first, middle))),
            None => (&blurs.first, None),
        };
        if let Some((first, middle)) = earlier {
            for backdrop in std::iter::once(first).chain(middle) {
                let layer = self.backdrop_layer(target, fades, &backdrop.blur)?;
                let mut pending = Pending::new();
                self.queue_backdrop_runs(image, &mut pending, &backdrop.runs, &layer)?;
                self.flush(image, &mut pending, &mut None)?;
            }
        }
        let layer = self.backdrop_layer(target, fades, &last.blur)?;
        let mut pending = Pending::new();
        self.queue_backdrop_runs(image, &mut pending, &last.runs, &layer)?;
        self.record_geometry_runs(target, image, pending, None, following)
    }

    fn queue_backdrop_runs(
        &mut self,
        image: Recorder::Image,
        pending: &mut Pending<Recorder::Draw>,
        runs: &[DrawRun<Recorder::Sampling>],
        layer: &SampledLayer<Recorder::View>,
    ) -> Result<(), Recorder::Error> {
        for run in runs {
            if run.reads.is_some() {
                self.flush(image, pending, &mut None)?;
                self.draw_over(image, run, Some(layer))?;
            } else {
                self.prepare_into(pending, run, Some((&layer.view, layer.window)))?;
            }
        }
        Ok(())
    }

    fn backdrop_layer(
        &mut self,
        target: usize,
        fades: &[FadeBelow<Recorder::Sampling>],
        blur: &BlurJob,
    ) -> Result<SampledLayer<Recorder::View>, Recorder::Error> {
        let (seen, valid) = if fades.is_empty() {
            (
                self.images.targets[target],
                self.valid.within(target, &blur.read),
            )
        } else {
            self.view_through_fades(target, fades, &blur.read)?
        };
        let seen = self.recorder.view_of(seen);
        self.blur(seen, valid_bounds(valid.as_ref())?, blur)
    }

    fn geometry(
        &mut self,
        target: usize,
        start: Option<&PassStart>,
        runs: &[GeometryRun<Recorder::Sampling>],
    ) -> Result<(), Recorder::Error> {
        let image = self.images.targets[target];
        let clear = match start {
            Some(PassStart::Clear(cleared)) => {
                self.valid.start(target, &cleared.range);
                Some(ClearPlan::new(
                    cleared.clone(),
                    target,
                    ClearState::Required,
                ))
            }
            Some(PassStart::ClearReplaced(cleared)) => {
                self.valid.start(target, &cleared.range);
                Some(ClearPlan::new(
                    cleared.clone(),
                    target,
                    ClearState::ReplacedByFirstDraw,
                ))
            }
            Some(PassStart::OverHostPixels(cleared)) => {
                self.valid.start(target, &cleared.range);
                None
            }
            Some(PassStart::CopyOf { source, range }) => {
                let copied_start = self.valid.start_from_copy(*source, target, range);
                let outside = if copied_start.cleared.is_some() {
                    CopyOutside::Keep
                } else {
                    CopyOutside::Discard
                };
                if let Some(cleared) = copied_start.cleared {
                    let transparent = PassClear {
                        color: [0.0; 4],
                        range: cleared,
                    };
                    self.render(
                        image,
                        Pending::new(),
                        Some(ClearPlan::new(transparent, target, ClearState::Required)),
                    )?;
                }
                if let Some(copied) = &copied_start.copied {
                    let source = self.images.targets[*source];
                    self.recorder.copy_range(source, image, copied, outside)?;
                }
                None
            }
            None => None,
        };
        self.record_geometry_runs(target, image, Pending::new(), clear, runs)
    }

    fn record_geometry_runs(
        &mut self,
        target: usize,
        image: Recorder::Image,
        mut pending: Pending<Recorder::Draw>,
        mut clear: Option<ClearPlan>,
        runs: &[GeometryRun<Recorder::Sampling>],
    ) -> Result<(), Recorder::Error> {
        for run in runs {
            let (input, runs) = match run {
                GeometryRun::Draw(run) if run.reads.is_none() => {
                    self.prepare_into(&mut pending, run, None)?;
                    continue;
                }
                GeometryRun::Draw(run) => {
                    self.flush(image, &mut pending, &mut clear)?;
                    (None, std::slice::from_ref(run))
                }
                GeometryRun::Program { sight, runs } => {
                    self.flush(image, &mut pending, &mut clear)?;
                    (Some(self.sight(target, sight)?), runs.as_slice())
                }
            };
            for run in runs {
                self.draw_over(image, run, input.as_ref())?;
            }
        }
        self.flush(image, &mut pending, &mut clear)
    }

    fn record_clustered_runs(
        &mut self,
        target: usize,
        image: Recorder::Image,
        mut clusters: DrawClusters<Recorder::Draw>,
        runs: &[GeometryRun<Recorder::Sampling>],
    ) -> Result<(), Recorder::Error> {
        for run in runs {
            let (input, runs) = match run {
                GeometryRun::Draw(run) if run.reads.is_none() => {
                    if let Some(draw) = self.prepare_draw(run, None)? {
                        clusters.push_following(draw, run.scissor.clone());
                    }
                    continue;
                }
                GeometryRun::Draw(run) => {
                    let flush_regions = [run.reads.as_ref(), Some(&run.scissor)];
                    for cluster in clusters.take_overlapping(flush_regions.into_iter().flatten()) {
                        self.recorder.render(image, cluster_pass(cluster))?;
                    }
                    (None, std::slice::from_ref(run))
                }
                GeometryRun::Program { sight, runs } => {
                    for cluster in clusters.take_all() {
                        self.recorder.render(image, cluster_pass(cluster))?;
                    }
                    (Some(self.sight(target, sight)?), runs.as_slice())
                }
            };
            for run in runs {
                self.draw_over(image, run, input.as_ref())?;
            }
        }
        for cluster in clusters.take_all() {
            self.recorder.render(image, cluster_pass(cluster))?;
        }
        Ok(())
    }

    fn flush(
        &mut self,
        image: Recorder::Image,
        pending: &mut Pending<Recorder::Draw>,
        clear: &mut Option<ClearPlan>,
    ) -> Result<(), Recorder::Error> {
        let taken = std::mem::replace(pending, Pending::new());
        self.render(image, taken, clear.take())
    }

    fn sight(
        &mut self,
        target: usize,
        sight: &ProgramSight<Recorder::Sampling>,
    ) -> Result<SampledLayer<Recorder::View>, Recorder::Error> {
        let (seen, valid) = self.view_through_fades(target, &sight.fades, &sight.read)?;
        let window = window(valid.as_ref())?;
        if let Some(blur) = &sight.blur {
            let source = self.recorder.view_of(seen);
            let blurred = self.blur(source, window.valid, &blur.job)?;
            self.draw_over(seen, &blur.blurred_over, Some(&blurred))?;
        }
        let view = self.recorder.view_of(seen);
        self.recorder.ready_to_sample(&view)?;
        Ok(SampledLayer { view, window })
    }

    fn filter(
        &mut self,
        source: usize,
        run: &DrawRun<Recorder::Sampling>,
    ) -> Result<Recorder::Image, Recorder::Error> {
        let filtered = self.fade_view(0)?;
        let layer = self.images.targets[source];
        let valid = self.valid.of(source).cloned();
        if let Some(valid) = &valid {
            self.recorder
                .copy_range(layer, filtered, valid, CopyOutside::Discard)?;
        }
        let view = self.recorder.view_of(layer);
        self.recorder.ready_to_sample(&view)?;
        let input = SampledLayer {
            view,
            window: window(valid.as_ref())?,
        };
        self.draw_over(filtered, run, Some(&input))?;
        Ok(filtered)
    }

    fn view_through_fades(
        &mut self,
        target: usize,
        fades: &[FadeBelow<Recorder::Sampling>],
        read: &PixelRange,
    ) -> Result<(Recorder::Image, Option<PixelRange>), Recorder::Error> {
        let layer = self.images.targets[target];
        if fades.is_empty() {
            let seen = self.fade_view(0)?;
            self.recorder
                .copy_range(layer, seen, read, CopyOutside::Discard)?;
            return Ok((seen, self.valid.within(target, read)));
        }
        let (mut seen, mut seen_window) = (layer, window(self.valid.of(target))?);
        for (nth, fade) in fades.iter().enumerate() {
            let view = self.fade_view(nth)?;
            let below = self.images.targets[fade.below];
            self.recorder
                .copy_range(below, view, read, CopyOutside::Discard)?;
            let seen_view = self.recorder.view_of(seen);
            self.recorder.ready_to_sample(&seen_view)?;
            let mixed = SampledLayer {
                view: seen_view,
                window: seen_window,
            };
            self.draw_over(view, &fade.mix, Some(&mixed))?;
            seen = view;
            seen_window = window(Some(read))?;
        }
        Ok((seen, Some(read.clone())))
    }

    fn fade_view(&self, nth: usize) -> Result<Recorder::Image, GpuDrawError> {
        let views = &self.images.fade_views;
        (nth.checked_rem(views.len()))
            .and_then(|at| views.get(at).copied())
            .ok_or(GpuDrawError::ReadWithoutView)
    }

    fn destination_copy(&self) -> Result<Recorder::Image, GpuDrawError> {
        (self.images.destination_copy).ok_or(GpuDrawError::ReadWithoutCopy)
    }

    fn draw_over(
        &mut self,
        image: Recorder::Image,
        run: &DrawRun<Recorder::Sampling>,
        layer: Option<&SampledLayer<Recorder::View>>,
    ) -> Result<(), Recorder::Error> {
        if let Some(reads) = &run.reads {
            let copy = self.destination_copy()?;
            self.recorder
                .copy_range(image, copy, reads, CopyOutside::Discard)?;
            let copied = self.recorder.view_of(copy);
            self.recorder.ready_to_sample(&copied)?;
        }
        let mut pending = Pending::new();
        self.prepare_into(
            &mut pending,
            run,
            layer.map(|layer| (&layer.view, layer.window)),
        )?;
        self.render(image, pending, None)
    }

    fn prepare_draw(
        &mut self,
        run: &DrawRun<Recorder::Sampling>,
        layer: Option<(&Recorder::View, SampledWindow)>,
    ) -> Result<Option<Recorder::Draw>, Recorder::Error> {
        if covers_no_pixels(&run.scissor) {
            return Ok(None);
        }
        let destination = (run.route.reads_destination())
            .then(|| self.destination_copy())
            .transpose()?
            .map(|copy| self.recorder.view_of(copy));
        let inputs = DrawInputs {
            window: layer.map(|(_, window)| window),
            layer: (layer.filter(|_| run.shading.samples_a_layer())).map(|(view, _)| view),
            destination,
        };
        Ok(Some(self.recorder.prepare(run, inputs)?))
    }

    fn prepare_into(
        &mut self,
        pending: &mut Pending<Recorder::Draw>,
        run: &DrawRun<Recorder::Sampling>,
        layer: Option<(&Recorder::View, SampledWindow)>,
    ) -> Result<(), Recorder::Error> {
        if let Some(draw) = self.prepare_draw(run, layer)? {
            pending.push(draw, run.route, run.scissor.clone());
        }
        Ok(())
    }

    fn blur(
        &mut self,
        view: Recorder::View,
        valid: [i32; 4],
        job: &BlurJob,
    ) -> Result<SampledLayer<Recorder::View>, Recorder::Error> {
        let shelves = ScratchShelves::single(job.scratch_size());
        let batch = record_blur_batch(&mut self.recorder, view, (job, valid), &[], &shelves)?;
        Ok(SampledLayer {
            view: batch.view,
            window: batch.first,
        })
    }

    fn render(
        &mut self,
        image: Recorder::Image,
        pending: Pending<Recorder::Draw>,
        clear: Option<ClearPlan>,
    ) -> Result<(), Recorder::Error> {
        let Some(pass) = pending.into_pass(clear, &self.whole) else {
            return Ok(());
        };
        self.recorder.render(image, pass)
    }
}

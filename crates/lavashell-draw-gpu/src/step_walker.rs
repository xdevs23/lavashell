// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::pass_constants::{BlurSourceWindow, HalfScaleUpsample, SampledWindow, valid_bounds};
use crate::pixel_ranges::{covering, covers_no_pixels};
use crate::steps::{
    BlurJob, BlurPass, DrawRun, FadeBelow, GeometryRun, PassClear, PassStart, ProgramSight, Step,
};
use crate::valid_pixels::ValidPixels;
use lavashell_draw::{PixelExtent, PixelRange, WorkingTargetId};
use lavashell_enum_values::enum_with_values;

const VIEWS_THAT_ALTERNATE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClearReach {
    Range,
    RenderArea,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOutside {
    Keep,
    Discard,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PassLoad {
    Keep,
    ClearRenderArea(PassClear),
    ClearRange(PassClear),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SampledLayer<View> {
    pub view: View,
    pub window: SampledWindow,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ScratchSlot {
        First,
        Second,
    }

    pub const ALL;
}

pub struct DrawInputs<'layer, View> {
    pub window: Option<SampledWindow>,
    pub layer: Option<&'layer View>,
    pub destination: Option<View>,
}

pub struct RenderedPass<Draw> {
    pub load: PassLoad,
    pub draws: Vec<Draw>,
    pub written: PixelRange,
}

pub struct WorkingImages<Image> {
    pub targets: Vec<Image>,
    pub fade_views: Vec<Image>,
    pub destination_copy: Option<Image>,
}

pub trait StepRecorder {
    type Sampling: Copy;
    type Image: Copy;
    type View;
    type Draw;
    type Error: From<GpuDrawError>;

    fn view_of(&self, image: Self::Image) -> Self::View;

    fn ready_to_sample(&mut self, view: &Self::View) -> Result<(), Self::Error>;

    fn copy_range(
        &mut self,
        source: Self::Image,
        destination: Self::Image,
        range: &PixelRange,
        outside: CopyOutside,
    ) -> Result<(), Self::Error>;

    fn scratch_view(&self, slot: ScratchSlot) -> Result<Self::View, Self::Error>;

    fn blur_pass(
        &mut self,
        pass: &BlurPass,
        source: &Self::View,
        window: BlurSourceWindow,
        slot: ScratchSlot,
        job: &BlurJob,
    ) -> Result<(), Self::Error>;

    fn prepare(
        &mut self,
        run: &DrawRun<Self::Sampling>,
        inputs: DrawInputs<'_, Self::View>,
    ) -> Result<Self::Draw, Self::Error>;

    fn render(
        &mut self,
        image: Self::Image,
        pass: RenderedPass<Self::Draw>,
    ) -> Result<(), Self::Error>;
}

pub struct StepWalker<Recorder: StepRecorder> {
    recorder: Recorder,
    images: WorkingImages<Recorder::Image>,
    valid: ValidPixels,
    whole: PixelRange,
}

struct Pending<Draw> {
    draws: Vec<Draw>,
    scissors: Vec<PixelRange>,
}

impl<Draw> Pending<Draw> {
    const fn new() -> Self {
        Self {
            draws: Vec::new(),
            scissors: Vec::new(),
        }
    }
}

#[must_use]
pub(crate) fn fade_views_needed<Sampling>(steps: &[Step<Sampling>]) -> usize {
    (steps.iter().map(Step::views_through_fades))
        .max()
        .unwrap_or(0)
        .min(VIEWS_THAT_ALTERNATE)
}

fn window(valid: Option<&PixelRange>) -> Result<SampledWindow, GpuDrawError> {
    Ok(SampledWindow {
        offset: [0, 0],
        valid: valid_bounds(valid)?,
        upsample: None,
    })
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

impl PassLoad {
    fn of(clear: Option<(PassClear, ClearReach)>, whole: &PixelRange) -> Self {
        match clear {
            Some((clear, reach)) if reach == ClearReach::RenderArea || clear.range == *whole => {
                Self::ClearRenderArea(clear)
            }
            Some((clear, _)) if !covers_no_pixels(&clear.range) => Self::ClearRange(clear),
            Some(_) | None => Self::Keep,
        }
    }

    const fn cleared(&self) -> Option<&PixelRange> {
        match self {
            Self::Keep => None,
            Self::ClearRenderArea(clear) | Self::ClearRange(clear) => Some(&clear.range),
        }
    }
}

impl ScratchSlot {
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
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
                blur,
                run,
                ..
            } => {
                let (seen, valid) = if fades.is_empty() {
                    (
                        self.images.targets[*target],
                        self.valid.within(*target, &blur.read),
                    )
                } else {
                    self.view_through_fades(*target, fades, &blur.read)?
                };
                let seen = self.recorder.view_of(seen);
                let layer = self.blur(seen, valid_bounds(valid.as_ref())?, blur)?;
                self.draw_over(self.images.targets[*target], run, Some(&layer))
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

    fn geometry(
        &mut self,
        target: usize,
        start: Option<&PassStart>,
        runs: &[GeometryRun<Recorder::Sampling>],
    ) -> Result<(), Recorder::Error> {
        let image = self.images.targets[target];
        let mut clear = None;
        match start {
            Some(PassStart::Clear(cleared)) => {
                self.valid.start(target, &cleared.range);
                clear = Some((cleared.clone(), ClearReach::of(target)));
            }
            Some(PassStart::OverHostPixels(cleared)) => {
                self.valid.start(target, &cleared.range);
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
                        Some((transparent, ClearReach::of(target))),
                    )?;
                }
                if let Some(copied) = &copied_start.copied {
                    let source = self.images.targets[*source];
                    self.recorder.copy_range(source, image, copied, outside)?;
                }
            }
            None => {}
        }
        let mut pending = Pending::new();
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

    fn flush(
        &mut self,
        image: Recorder::Image,
        pending: &mut Pending<Recorder::Draw>,
        clear: &mut Option<(PassClear, ClearReach)>,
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
        self.prepare_into(&mut pending, run, layer)?;
        self.render(image, pending, None)
    }

    fn prepare_into(
        &mut self,
        pending: &mut Pending<Recorder::Draw>,
        run: &DrawRun<Recorder::Sampling>,
        layer: Option<&SampledLayer<Recorder::View>>,
    ) -> Result<(), Recorder::Error> {
        if covers_no_pixels(&run.scissor) {
            return Ok(());
        }
        let destination = (run.route.reads_destination())
            .then(|| self.destination_copy())
            .transpose()?
            .map(|copy| self.recorder.view_of(copy));
        let inputs = DrawInputs {
            window: layer.map(|layer| layer.window),
            layer: (layer.filter(|_| run.shading.samples_a_layer())).map(|layer| &layer.view),
            destination,
        };
        pending.draws.push(self.recorder.prepare(run, inputs)?);
        pending.scissors.push(run.scissor.clone());
        Ok(())
    }

    fn blur(
        &mut self,
        view: Recorder::View,
        valid: [i32; 4],
        job: &BlurJob,
    ) -> Result<SampledLayer<Recorder::View>, Recorder::Error> {
        let first = job.first_source(valid)?;
        let (mut source, mut window) = (view, first);
        let slots = ScratchSlot::ALL.into_iter().cycle();
        for (pass, slot) in job.pass_sequence().iter().zip(slots) {
            self.recorder.ready_to_sample(&source)?;
            if !covers_no_pixels(&pass.written) {
                (self.recorder).blur_pass(pass, &source, window, slot, job)?;
            }
            source = self.recorder.scratch_view(slot)?;
            window = BlurSourceWindow::written_in(pass.size, &pass.written)?;
        }
        self.recorder.ready_to_sample(&source)?;
        Ok(SampledLayer {
            view: source,
            window: SampledWindow {
                offset: first.window.offset,
                valid: window.window.valid,
                upsample: (job.levels >= 1).then_some(HalfScaleUpsample {
                    edge: job.edge,
                    source_size: window.size,
                }),
            },
        })
    }

    fn render(
        &mut self,
        image: Recorder::Image,
        pending: Pending<Recorder::Draw>,
        clear: Option<(PassClear, ClearReach)>,
    ) -> Result<(), Recorder::Error> {
        let load = PassLoad::of(clear, &self.whole);
        let Some(written) = covering(load.cleared().into_iter().chain(&pending.scissors)) else {
            return Ok(());
        };
        let pass = RenderedPass {
            load,
            draws: pending.draws,
            written,
        };
        self.recorder.render(image, pass)
    }
}

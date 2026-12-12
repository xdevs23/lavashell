// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::pass_constants::{BlurSourceWindow, SampledWindow};
use crate::pixel_ranges::{covering, covers, covers_no_pixels};
use crate::steps::{BlurJob, DrawRun, PassClear};
use lavashell_draw::{PixelRange, WorkingTargetId};
use lavashell_draw_shaders::{BlendRoute, BlurStep};
use lavashell_enum_values::enum_with_values;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClearReach {
    Range,
    RenderArea,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClearState {
    Required,
    ReplacedByFirstDraw,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClearPlan {
    clear: PassClear,
    reach: ClearReach,
    state: ClearState,
}

impl ClearPlan {
    pub(super) const fn new(clear: PassClear, target: usize, state: ClearState) -> Self {
        Self {
            clear,
            reach: ClearReach::of(target),
            state,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOutside {
    Keep,
    Discard,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PassLoad {
    Keep,
    Discard,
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

#[derive(Clone, Debug, PartialEq)]
pub struct BlurDraw<'job> {
    pub written: PixelRange,
    pub destination_offset: [i32; 2],
    pub window: BlurSourceWindow,
    pub job: &'job BlurJob,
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
        step: BlurStep,
        source: &Self::View,
        slot: ScratchSlot,
        draws: &[BlurDraw<'_>],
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

impl ClearReach {
    pub(super) const fn of(target: usize) -> Self {
        if target == WorkingTargetId::ROOT.slot() {
            Self::Range
        } else {
            Self::RenderArea
        }
    }
}

impl PassLoad {
    pub(super) fn of(clear: Option<ClearPlan>, whole: &PixelRange) -> Self {
        match clear {
            Some(plan) if plan.reach == ClearReach::RenderArea || plan.clear.range == *whole => {
                Self::ClearRenderArea(plan.clear)
            }
            Some(plan) if !covers_no_pixels(&plan.clear.range) => Self::ClearRange(plan.clear),
            Some(_) | None => Self::Keep,
        }
    }

    pub(super) const fn cleared(&self) -> Option<&PixelRange> {
        match self {
            Self::Keep | Self::Discard => None,
            Self::ClearRenderArea(clear) | Self::ClearRange(clear) => Some(&clear.range),
        }
    }
}

pub(super) struct Pending<Draw> {
    draws: Vec<Draw>,
    scissors: Vec<PixelRange>,
    first_overwrite: Option<PixelRange>,
}

impl<Draw> Pending<Draw> {
    pub(super) const fn new() -> Self {
        Self {
            draws: Vec::new(),
            scissors: Vec::new(),
            first_overwrite: None,
        }
    }

    pub(super) fn push(&mut self, draw: Draw, route: BlendRoute, scissor: PixelRange) {
        if self.draws.is_empty() && route == BlendRoute::Overwrite {
            self.first_overwrite = Some(scissor.clone());
        }
        self.draws.push(draw);
        self.scissors.push(scissor);
    }

    pub(super) fn into_pass(
        self,
        clear: Option<ClearPlan>,
        whole: &PixelRange,
    ) -> Option<RenderedPass<Draw>> {
        let replaced = clear
            .as_ref()
            .is_some_and(|plan| plan.state == ClearState::ReplacedByFirstDraw);
        let load = PassLoad::of(clear, whole);
        let written = covering(load.cleared().into_iter().chain(&self.scissors))?;
        let load = match (&load, &self.first_overwrite) {
            (PassLoad::ClearRenderArea(cleared), Some(overwritten))
                if replaced
                    && covers(overwritten, &cleared.range)
                    && covers(overwritten, &written) =>
            {
                PassLoad::Discard
            }
            _ => load,
        };
        Some(RenderedPass {
            load,
            draws: self.draws,
            written,
        })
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

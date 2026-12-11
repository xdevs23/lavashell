// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::pass_constants::{BlurSourceWindow, SampledWindow};
use crate::pixel_ranges::covers_no_pixels;
use crate::steps::{BlurJob, DrawRun, PassClear};
use lavashell_draw::{PixelRange, WorkingTargetId};
use lavashell_draw_shaders::BlurStep;
use lavashell_enum_values::enum_with_values;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClearReach {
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
    pub(super) fn of(clear: Option<(PassClear, ClearReach)>, whole: &PixelRange) -> Self {
        match clear {
            Some((clear, reach)) if reach == ClearReach::RenderArea || clear.range == *whole => {
                Self::ClearRenderArea(clear)
            }
            Some((clear, _)) if !covers_no_pixels(&clear.range) => Self::ClearRange(clear),
            Some(_) | None => Self::Keep,
        }
    }

    pub(super) const fn cleared(&self) -> Option<&PixelRange> {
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

// SPDX-License-Identifier: GPL-3.0-only
use crate::steps::RootStart;
use lavashell_draw::{ExternalImageId, OutputHeadroom, ProgramId};
use lavashell_draw_shaders::shader_codes::ExternalFiltering;
use std::fmt::Debug;
use std::hash::Hash;

pub trait ExternalSamplingKey: Copy + Eq + Hash + Debug {}

impl<Sampling: Copy + Eq + Hash + Debug> ExternalSamplingKey for Sampling {}

pub trait ProgramSupport {
    fn draws_program(&self, program: ProgramId) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexelExtent {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledExternal<Sampling> {
    pub extent: TexelExtent,
    pub sampling: Sampling,
    pub filtering: ExternalFiltering,
    pub crop_inset: f32,
}

pub trait BoundExternalImages {
    type Sampling;

    fn sampled(&self, image: &ExternalImageId) -> Option<SampledExternal<Self::Sampling>>;
}

#[derive(Clone, Copy)]
pub struct RootInputs<'frame, Sampling> {
    pub external: &'frame dyn BoundExternalImages<Sampling = Sampling>,
    pub start: RootStart,
    pub output_headroom: OutputHeadroom,
}

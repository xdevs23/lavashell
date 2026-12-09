// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::ExternalImageId;
use lavashell_draw_gpu::{BoundExternalImages, SampledExternal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ExternalSampling {}

pub(crate) struct NoExternalImages;

impl BoundExternalImages for NoExternalImages {
    type Sampling = ExternalSampling;

    fn sampled(&self, _: &ExternalImageId) -> Option<SampledExternal<ExternalSampling>> {
        None
    }
}

pub(crate) type Shading = lavashell_draw_gpu::Shading<ExternalSampling>;
pub(crate) type ImageTexture = lavashell_draw_gpu::ImageTexture<ExternalSampling>;
pub(crate) type DrawRun = lavashell_draw_gpu::DrawRun<ExternalSampling>;
pub(crate) type Step = lavashell_draw_gpu::Step<ExternalSampling>;
pub(crate) type FrameData = lavashell_draw_gpu::FrameData<ExternalSampling>;

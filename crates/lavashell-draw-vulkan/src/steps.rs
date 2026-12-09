// SPDX-License-Identifier: GPL-3.0-only
use lavashell_vulkan::ExternalSampling;

pub(crate) type Shading = lavashell_draw_gpu::Shading<ExternalSampling>;
pub(crate) type ImageTexture = lavashell_draw_gpu::ImageTexture<ExternalSampling>;
pub(crate) type DrawRun = lavashell_draw_gpu::DrawRun<ExternalSampling>;
pub(crate) type FadeBelow = lavashell_draw_gpu::FadeBelow<ExternalSampling>;
pub(crate) type ProgramSight = lavashell_draw_gpu::ProgramSight<ExternalSampling>;
pub(crate) type GeometryRun = lavashell_draw_gpu::GeometryRun<ExternalSampling>;
pub(crate) type Step = lavashell_draw_gpu::Step<ExternalSampling>;
pub(crate) type FrameData = lavashell_draw_gpu::FrameData<ExternalSampling>;

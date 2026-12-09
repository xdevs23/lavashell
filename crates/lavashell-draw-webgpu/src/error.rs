// SPDX-License-Identifier: GPL-3.0-only
use crate::BACKEND_NAME;
use lavashell_draw::{DrawError, PixelRange, ProgramRegisteredTwice};
use lavashell_draw_gpu::{CountedValue, GpuDrawError};
use lavashell_draw_shaders::{DrawShaderError, ShaderProgram};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_webgpu::{DeviceLossReason, DeviceLost, TextureFormat, TextureUse, WebGpuError};
use std::num::TryFromIntError;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendStep {
    CreateLayouts,
    CreateSurfaceTextures,
    UploadFrameData,
    BindFrameData,
    RecordFrame,
}

#[derive(Debug, thiserror::Error)]
pub enum WebGpuDrawError {
    #[error("a WebGPU call failed in the backend step {step:?}")]
    WebGpu {
        step: BackendStep,
        #[source]
        source: WebGpuError,
    },
    #[error("cannot read the programs registered for drawing")]
    ReadPrograms(#[source] ProgramRegisteredTwice),
    #[error(transparent)]
    Shaders(#[from] DrawShaderError),
    #[error(transparent)]
    Gpu(#[from] GpuDrawError),
    #[error(
        "WebGPU could not create the pipeline of the {entry_point} entry point of the {program:?} program"
    )]
    CompileProgram {
        program: ShaderProgram,
        entry_point: &'static str,
        #[source]
        source: WebGpuError,
    },
    #[error(
        "the pipeline of the {entry_point} entry point of the {program:?} program has no shader module prepared"
    )]
    UnpreparedShaderModule {
        program: ShaderProgram,
        entry_point: &'static str,
    },
    #[error(
        "a draw uses the pipeline of the {entry_point} entry point of the {program:?} program, which the backend did not compile"
    )]
    PipelineNotCompiled {
        program: ShaderProgram,
        entry_point: &'static str,
    },
    #[error("the bytes {bytes:?} written from staging reach beyond the {staged} staged bytes")]
    UnstagedBytes { bytes: Range<usize>, staged: usize },
    #[error("a pass writes the region {0:?}, which covers no pixels")]
    RegionWithoutPixels(PixelRange),
    #[error("a pipeline layout has no bind group layout for group {group}")]
    UnplacedBindGroup { group: u32 },
    #[error("a draw reads constants, but the frame uploaded none")]
    UnboundConstants,
    #[error("the frame blurs, but its surface does not have blur scratch textures")]
    BlurWithoutScratch,
    #[error(
        "the render target has the format {format:?}, which the backend has no output encoding for"
    )]
    RenderTargetFormat { format: TextureFormat },
    #[error("the backend draws into the render target through {required:?}, which it lacks")]
    RenderTargetUse { required: TextureUse },
    #[error("the backend is offered a device, but no pipelines compiled for it")]
    PipelinesNotOffered,
    #[error("cannot prepare WebGPU pipelines for the offered device")]
    PreparePipelines(#[source] Arc<DrawError>),
    #[error("the pipelines offered to the backend were compiled for another device")]
    ForeignPipelines,
    #[error("the browser lost the GPU device the backend draws with: {0:?}")]
    DeviceLost(Arc<DeviceLost>),
    #[error("the WebGPU layer offers no timestamp queries to time the passes the backend draws")]
    NoTimestampQueries,
}

impl WebGpuDrawError {
    pub(crate) fn at(step: BackendStep) -> impl Fn(WebGpuError) -> Self {
        move |source| Self::WebGpu { step, source }
    }

    pub(crate) const fn compile(
        program: ShaderProgram,
        entry_point: &'static str,
    ) -> impl Fn(WebGpuError) -> Self {
        move |source| Self::CompileProgram {
            program,
            entry_point,
            source,
        }
    }

    pub(crate) fn range(value: CountedValue) -> impl Fn(TryFromIntError) -> Self {
        move |source| Self::Gpu(GpuDrawError::range(value)(source))
    }

    pub(crate) const fn too_large(value: CountedValue) -> Self {
        Self::Gpu(GpuDrawError::TooLarge { value })
    }
}

const fn next_step_after_loss(lost: &DeviceLost) -> NextStep {
    match lost {
        DeviceLost::Reported {
            reason: DeviceLossReason::Unknown,
            ..
        } => NextStep::UpdateGraphicsDriver,
        DeviceLost::Reported {
            reason: DeviceLossReason::Destroyed,
            ..
        }
        | DeviceLost::Rejected(_) => NextStep::ReportTheFailure,
    }
}

impl NamesNextStep for WebGpuDrawError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Gpu(failure) => failure.next_step(),
            Self::ReadPrograms(failure) => failure.next_step(),
            Self::PreparePipelines(failure) => failure.next_step(),
            Self::DeviceLost(lost) => next_step_after_loss(lost),
            Self::WebGpu { .. }
            | Self::Shaders(_)
            | Self::CompileProgram { .. }
            | Self::UnpreparedShaderModule { .. }
            | Self::PipelineNotCompiled { .. }
            | Self::UnstagedBytes { .. }
            | Self::UnplacedBindGroup { .. }
            | Self::RegionWithoutPixels(_)
            | Self::UnboundConstants
            | Self::BlurWithoutScratch
            | Self::RenderTargetFormat { .. }
            | Self::RenderTargetUse { .. }
            | Self::PipelinesNotOffered
            | Self::ForeignPipelines
            | Self::NoTimestampQueries => NextStep::ReportTheFailure,
        }
    }
}

impl From<WebGpuDrawError> for DrawError {
    fn from(failure: WebGpuDrawError) -> Self {
        match failure {
            WebGpuDrawError::Gpu(failure) => failure.into_draw_error(BACKEND_NAME),
            failure => Self::BackendFailed {
                backend: BACKEND_NAME,
                failure: ErasedFailure::of(failure),
            },
        }
    }
}

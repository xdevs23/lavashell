// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::NumberError;
use lavashell_draw::DrawError as BackendDrawError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::FramePlanError;
use lavashell_store::SelectionError;
use lavashell_web::WebControlError;
use lavashell_webgpu::{
    CanvasFormat, DeviceLossReason, DeviceLost, UncapturedError, UncapturedErrorKind,
    WebGpuAcquireError, WebGpuError,
};
use std::convert::Infallible;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("a WebGPU device could not be acquired")]
    AcquireDevice(#[source] Arc<WebGpuAcquireError>),
    #[error("the WebGPU device was lost and cannot be reused: {0:?}")]
    DeviceLost(Arc<DeviceLost>),
    #[error("the WebGPU device was marked lost without a browser loss report")]
    DeviceLostWithoutReason,
    #[error("the painter could not start")]
    CreatePainter(#[source] lavashell_renderer::Error),
    #[error("no WebGPU drawing backend registered for canvases could start")]
    SelectDrawBackend(#[source] SelectionError<BackendDrawError>),
    #[error("the WebGPU drawing backend does not encode the preferred canvas format {format:?}")]
    UnsupportedCanvasFormat { format: CanvasFormat },
    #[error("the WebGPU canvas surface could not be created")]
    CreateSurface(#[source] WebGpuError),
    #[error("the surface {0:?} is attached already")]
    AttachedTwice(SurfaceId),
    #[error("the surface {0:?} is not attached")]
    UnknownSurface(SurfaceId),
    #[error("no buffer of whole pixels covers the size of a surface")]
    BufferSize(#[source] NumberError),
}

const fn next_step_for_acquire(error: &WebGpuAcquireError) -> NextStep {
    match error {
        WebGpuAcquireError::Unavailable
        | WebGpuAcquireError::NoAdapter
        | WebGpuAcquireError::RequestAdapter(_)
        | WebGpuAcquireError::RequestDevice(_)
        | WebGpuAcquireError::AdapterFeatures(_)
        | WebGpuAcquireError::RequestedLimits(_)
        | WebGpuAcquireError::DeviceFeatures(_) => NextStep::UpdateGraphicsDriver,
        WebGpuAcquireError::NoWindow
        | WebGpuAcquireError::FeatureName(_)
        | WebGpuAcquireError::Limit(_)
        | WebGpuAcquireError::CanvasFormat => NextStep::ReportTheFailure,
    }
}

const fn next_step_for_loss(lost: &DeviceLost) -> NextStep {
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

impl NamesNextStep for StateError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::AcquireDevice(error) => next_step_for_acquire(error),
            Self::DeviceLost(lost) => next_step_for_loss(lost),
            Self::CreatePainter(error) => error.next_step(),
            Self::SelectDrawBackend(error) => error.next_step(),
            Self::DeviceLostWithoutReason
            | Self::CreateSurface(_)
            | Self::UnsupportedCanvasFormat { .. }
            | Self::AttachedTwice(_)
            | Self::UnknownSurface(_)
            | Self::BufferSize(_) => NextStep::ReportTheFailure,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DrawError {
    #[error(transparent)]
    State(#[from] StateError),
    #[error("the WebGPU device reported an uncaptured {:?} error: {}", .0.kind, .0.message)]
    Uncaptured(UncapturedError),
    #[error("the WebGPU canvas surface could not be configured")]
    ConfigureCanvas(#[source] WebGpuError),
    #[error("the current WebGPU canvas texture could not be acquired")]
    CurrentTexture(#[source] WebGpuError),
    #[error("a frame could not be planned")]
    Plan(#[source] FramePlanError<Infallible>),
    #[error("a frame could not be drawn")]
    Draw(#[source] BackendDrawError),
    #[error("the platform could not prepare the present of a frame")]
    Control(#[source] WebControlError),
}

impl NamesNextStep for DrawError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::State(error) => error.next_step(),
            Self::Uncaptured(error) => match error.kind {
                UncapturedErrorKind::OutOfMemory => NextStep::FreeGpuMemory,
                UncapturedErrorKind::Validation
                | UncapturedErrorKind::Internal
                | UncapturedErrorKind::Unknown => NextStep::ReportTheFailure,
            },
            Self::ConfigureCanvas(_) | Self::CurrentTexture(_) => NextStep::ReportTheFailure,
            Self::Plan(error) => error.next_step(),
            Self::Draw(error) => error.next_step(),
            Self::Control(error) => error.next_step(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CommitError {
    #[error(transparent)]
    State(#[from] StateError),
    #[error("the platform could not commit surface state")]
    Control(#[source] WebControlError),
}

impl NamesNextStep for CommitError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::State(error) => error.next_step(),
            Self::Control(error) => error.next_step(),
        }
    }
}

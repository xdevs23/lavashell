// SPDX-License-Identifier: GPL-3.0-only
use crate::error::next_step_after;
use crate::sctk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_event_loop::EventLoopFailure;
use lavashell_renderer::RendererFailure;
use sctk::reexports::client::ConnectError;
use sctk::reexports::client::backend::WaylandError;
use sctk::reexports::client::globals::{BindError, GlobalError};

#[derive(Debug, thiserror::Error)]
pub enum ConnectionError {
    #[error("the connection to the compositor could not be opened")]
    Connect(#[source] ConnectError),
    #[error("the globals of the compositor could not be read")]
    ReadGlobals(#[source] GlobalError),
    #[error("the requests could not be sent to the compositor")]
    Flush(#[source] WaylandError),
    #[error("wl_shm could not be bound")]
    BindShm(#[source] BindError),
    #[error("wl_compositor could not be bound")]
    BindCompositor(#[source] BindError),
    #[error("no renderer is registered for the display")]
    NoRendererRegistered,
    #[error("the registered renderer cannot draw on the display")]
    PrepareRenderer(#[source] RendererFailure),
}

#[derive(Debug, thiserror::Error)]
pub enum EventLoopError {
    #[error("the event loop could not be created")]
    CreateEventLoop(#[source] EventLoopFailure),
    #[error("the Wayland connection could not join the event loop")]
    WatchConnection(#[source] EventLoopFailure),
    #[error("the event loop failed to dispatch")]
    DispatchEvents(#[source] EventLoopFailure),
}

impl NamesNextStep for ConnectionError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Connect(_) => NextStep::StartInDesktopSession,
            Self::ReadGlobals(GlobalError::Backend(error)) | Self::Flush(error) => {
                next_step_after(error)
            }
            Self::ReadGlobals(GlobalError::InvalidId(_)) | Self::NoRendererRegistered => {
                NextStep::ReportTheFailure
            }
            Self::BindShm(_) | Self::BindCompositor(_) => NextStep::UseSupportingPlatform,
            Self::PrepareRenderer(error) => error.next_step(),
        }
    }
}

impl NamesNextStep for EventLoopError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::CreateEventLoop(failure) | Self::WatchConnection(failure) => failure.next_step(),
            Self::DispatchEvents(_) => NextStep::StartInDesktopSession,
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::ThreadCpuClockError;
use lavashell_core::keyboard::Key;
use lavashell_core::surface::SurfaceId;
use lavashell_draw_image::ImageFileError;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_ids::IdsExhausted;
use lavashell_platform::PlatformRequest;
use lavashell_test_draw_reference::PngWriteError;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no test platform connected inside `HostScript::serve`")]
    NotServed(#[source] mpsc::RecvError),
    #[error("the test platform cannot carry out the request {0:?}")]
    Unsupported(Box<PlatformRequest>),
    #[error("the test platform has no Linux key code to press {key:?}")]
    Press { key: Key },
    #[error("the test platform has numbered every key press it can")]
    NumberKeyPress(#[source] IdsExhausted),
    #[error("no open window has the app id {app_id}")]
    NoWindow { app_id: String },
    #[error("the test platform has not opened surface {} as a window", surface.get())]
    NotAWindow { surface: SurfaceId },
    #[error("frames keep arriving at {time:?} on the virtual clock, so the run never finishes")]
    NoRest { time: Duration },
    #[error("the run rests at {time:?} on the virtual clock without ending on its own")]
    RunNotEnded { time: Duration },
    #[error(
        "cannot read the CPU clock of the render thread around the readback of surface {}",
        surface.get()
    )]
    ReadReadbackCpuClock {
        surface: SurfaceId,
        #[source]
        source: ThreadCpuClockError,
    },
    #[error(
        "cannot read the CPU clock of the render thread for the frame shown by surface {}",
        surface.get()
    )]
    ReadRenderCpuClock {
        surface: SurfaceId,
        #[source]
        source: ThreadCpuClockError,
    },
    #[error(
        "the script cannot wait for the app to show a frame, since every sender that wakes it is dropped"
    )]
    AppWakesGone(#[source] mpsc::RecvError),
    #[error(
        "the expected frame never appeared before the app stopped waking the script at {time:?}"
    )]
    ConditionNotShown { time: Duration },
    #[error("no accessibility tree was published for window {app_id}")]
    NoAccessibilityTree { app_id: String },
    #[error("the accessibility action builder returned no action for window {app_id}")]
    NoAccessibilityAction { app_id: String },
    #[error("an action of the script failed")]
    Perform(#[source] std::io::Error),
    #[error("cannot decode the frame shown by surface {} to check what it shows", surface.get())]
    DecodeFrame {
        surface: SurfaceId,
        #[source]
        source: ImageFileError,
    },
    #[error("cannot encode the frame shown by surface {} as a PNG", surface.get())]
    EncodeFrame {
        surface: SurfaceId,
        #[source]
        source: PngWriteError,
    },
}

impl NamesNextStep for Error {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NotServed(_)
            | Self::Unsupported(_)
            | Self::Press { .. }
            | Self::NumberKeyPress(_)
            | Self::NoWindow { .. }
            | Self::NotAWindow { .. }
            | Self::NoRest { .. }
            | Self::RunNotEnded { .. }
            | Self::ReadReadbackCpuClock { .. }
            | Self::ReadRenderCpuClock { .. }
            | Self::AppWakesGone(_)
            | Self::ConditionNotShown { .. }
            | Self::NoAccessibilityTree { .. }
            | Self::NoAccessibilityAction { .. }
            | Self::Perform(_)
            | Self::DecodeFrame { .. }
            | Self::EncodeFrame { .. } => NextStep::ReportTheFailure,
        }
    }
}

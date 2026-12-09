// SPDX-License-Identifier: GPL-3.0-only
use super::{PipeError, WatchError};
use crate::display_frame_requests::DisplayFramesError;
use crate::native_window::WindowSizeStatus;
use lavashell_actor::LockPoisoned;
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::NumberError;
use lavashell_ids::IdsExhausted;
use lavashell_platform::{OutputId, PlatformRequest};
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum AospHostError {
    #[error("the host can execute only one run and has already executed it")]
    HostAlreadyServed,
    #[error("the host cannot use the lock of its channel")]
    HostChannelLock(#[from] LockPoisoned),
    #[error("the host cannot number another screen")]
    NumberScreen(#[source] IdsExhausted),
    #[error(
        "the frame timeline starts at zero, which a swapchain reads as a frame without a presentation time"
    )]
    TimelineStartsAtZero,
}

#[derive(Debug, thiserror::Error)]
pub enum AospError {
    #[error("the host cannot use the lock of its channel")]
    HostChannelLock(#[from] LockPoisoned),
    #[error(
        "the runtime sent a request for the surface {0:?}, which is not open on any screen of this host"
    )]
    UnknownSurface(SurfaceId),
    #[error("the host does not have the screen {0:?}")]
    NoScreen(OutputId),
    #[error("the host cannot number another input event")]
    NumberInputSerial(#[source] IdsExhausted),
    #[error("the host cannot number another touch seat")]
    NumberTouchSeat(#[source] IdsExhausted),
    #[error("the host numbered a touch seat beyond the range of touch ids")]
    TouchSeatBeyondTouchIds(#[source] TryFromIntError),
    #[error("the host cannot number another accessible view")]
    NumberAccessibleView(#[source] IdsExhausted),
    #[error("the host numbered an accessible view beyond the range of virtual view ids")]
    AccessibleViewBeyondViewIds(#[source] TryFromIntError),
    #[error(
        "the app created a second window on the screen {0:?} before it destroyed the first window there"
    )]
    SecondWindow(OutputId),
    #[error("cannot read the size of the native window of the host")]
    WindowSize(#[source] WindowSizeStatus),
    #[error("the layout size cannot fill the Surface")]
    FitLayout(#[source] NumberError),
    #[error("the monotonic clock of the device reads a negative or malformed time")]
    ReadMonotonicClock(#[source] TryFromIntError),
    #[error("the host cannot draw at the display refresh")]
    DisplayFrames(#[from] DisplayFramesError),
    #[error("an AOSP host does not support the request {0:?}")]
    Unsupported(Box<PlatformRequest>),
    #[error("cannot serve the watch requests")]
    Watch(#[from] WatchError),
    #[error("cannot move the bytes of pipe transfers")]
    Pipes(#[from] PipeError),
    #[error("the host cannot number another drag offer")]
    NumberDragOffer(#[source] IdsExhausted),
}

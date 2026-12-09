// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod accessibility;
mod capabilities;
mod captured_log;
mod detached_guest;
mod guest_side;
mod host_side;
mod input_routing;
mod refresh_pacing;
mod scene_streaming;
mod shown;
mod stopped_guest;

use lavashell_hosting::{ConnectError, GuestError};
use lavashell_runtime::{RunError, SetupError};
use lavashell_test_fixtures::child_test::ChildTestError;
use lavashell_test_platform::{HostBackend, TestPlatform};
use std::io;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Setup(#[from] SetupError),
    #[error(transparent)]
    Run(#[from] RunError<TestPlatform<HostBackend>>),
    #[error(transparent)]
    Platform(#[from] lavashell_test_platform::Error),
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error(transparent)]
    Guest(#[from] GuestError),
    #[error(transparent)]
    ChildTest(#[from] ChildTestError),
    #[error(transparent)]
    Handshake(#[from] lavashell_hosting_protocol::HandshakeError),
    #[error(transparent)]
    SendHello(#[from] lavashell_hosting_protocol::SocketSendError),
    #[error(transparent)]
    ReadMessage(#[from] lavashell_hosting_protocol::SocketReadError),
    #[error(transparent)]
    WriteMessage(#[from] lavashell_hosting_protocol::SocketWriteError),
    #[error(transparent)]
    SceneBase(
        #[from]
        lavashell_hosting_protocol::BaseNotFinished<lavashell_hosting_protocol::SceneRevision>,
    ),
    #[error(transparent)]
    AccessibilityBase(
        #[from]
        lavashell_hosting_protocol::BaseNotFinished<
            lavashell_hosting_protocol::AccessibilityRevision,
        >,
    ),
    #[error(transparent)]
    Image(#[from] lavashell_draw_image::ImageFileError),
    #[error(transparent)]
    Surfaces(#[from] lavashell_ids::IdsExhausted),
    #[error("the script did not record a frame of the host window")]
    NoFrame,
    #[error("the script did not record the expected accessibility tree or node")]
    NoAccessibilityTree,
    #[error("the host sent a FrameDue nudge while the guest was in Variable refresh")]
    UnexpectedFrameDue,
    #[error("the recorded frame has no pixel at {x}, {y}")]
    OutsideFrame { x: u32, y: u32 },
    #[error("the test process has a logger that is not the recorder of the test")]
    Logger(#[source] &'static log::SetLoggerError),
}

type TestResult = Result<(), TestError>;

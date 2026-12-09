// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::view::FrameError;
use lavashell_hosting_protocol::{
    AccessibilityRevision, BaseNotFinished, FrameReadError, HandshakeError, MessageReadError,
    SceneRevision, SocketReadError, SocketSendError, SocketWriteError,
};
use lavashell_ids::IdsExhausted;
use std::convert::Infallible;
use std::io;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum GuestError {
    #[error("cannot duplicate the socket to the host")]
    Duplicate(#[source] io::Error),
    #[error("cannot send the hello to the host")]
    SendHello(#[source] SocketSendError),
    #[error("the handshake with the host failed")]
    Handshake(#[source] HandshakeError),
    #[error("cannot make the socket to the host non-blocking")]
    NonBlocking(#[source] io::Error),
    #[error("the monotonic clock reported a negative time")]
    MonotonicClock(#[source] TryFromIntError),
    #[error("cannot wait for the socket to the host")]
    Wait(#[source] io::Error),
    #[error("the view reports a next deadline too far ahead to wait for")]
    Deadline(#[source] TryFromIntError),
    #[error("cannot read from the host")]
    Read(#[source] SocketReadError),
    #[error("cannot write to the host")]
    Write(#[source] SocketWriteError),
    #[error("cannot frame the view")]
    Frame(#[source] FrameError<Infallible>),
    #[error("every scene revision number is used")]
    SceneRevisions(#[source] IdsExhausted),
    #[error("every frame sequence number is used")]
    FrameSequences(#[source] IdsExhausted),
    #[error("a scene revision does not build on the revision the host received last")]
    SceneBase(#[source] BaseNotFinished<SceneRevision>),
    #[error("every accessibility revision number is used")]
    AccessibilityRevisions(#[source] IdsExhausted),
    #[error("an accessibility revision does not build on the revision the host received last")]
    AccessibilityBase(#[source] BaseNotFinished<AccessibilityRevision>),
}

impl GuestError {
    pub(super) fn means_host_closed(&self) -> bool {
        let gone = match self {
            Self::Write(SocketWriteError::Send(SocketSendError::Send(error)))
            | Self::Read(SocketReadError::Message(MessageReadError::Frame(
                FrameReadError::Read(error),
            ))) => Some(error.kind()),
            _ => None,
        };
        matches!(
            gone,
            Some(io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset)
        )
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::scene::tree::{ApplyError, RebuildError};
use lavashell_hosting_protocol::{
    HandshakeError, InputSequence, SocketReadError, SocketWriteError, SurfaceId,
};
use lavashell_ids::IdsExhausted;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum GuestDetached {
    #[error("cannot wait for the socket to the guest")]
    Wait(#[source] io::Error),
    #[error("the handshake with the guest failed")]
    Handshake(#[source] HandshakeError),
    #[error("cannot read from the guest")]
    Read(#[source] SocketReadError),
    #[error("cannot write to the guest")]
    Write(#[source] SocketWriteError),
    #[error("the guest closed its end of the socket")]
    Ended,
    #[error("a scene revision sent by the guest does not fit the scene it builds on")]
    Scene(#[source] ApplyError),
    #[error("cannot rebuild the scene of the guest for another surface")]
    Rebuild(#[source] RebuildError),
    #[error("the guest uses surface {0:?}, which the host never handed out")]
    UnknownSurface(SurfaceId),
    #[error("the guest sent a scene frame outside an open revision")]
    UnexpectedSceneFrame,
    #[error("the guest sent a verdict on input {0:?}, which is not awaiting one")]
    UnsentInput(InputSequence),
    #[error("every input sequence number is used")]
    InputSequencesExhausted(#[source] IdsExhausted),
    #[error("every frame sequence number is used")]
    FrameSequencesExhausted(#[source] IdsExhausted),
    #[error("the thread that serves the guest panicked")]
    Panicked,
    #[error("the thread that serves the guest ended without reporting why")]
    ServingEnded,
}

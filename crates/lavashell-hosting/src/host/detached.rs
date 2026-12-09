// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::scene::tree::{ApplyError, RebuildError};
use lavashell_core::ui::NodeId;
use lavashell_hosting_protocol::{
    HandshakeError, InputSequence, SocketReadError, SocketWriteError, SurfaceId,
};
use lavashell_ids::IdsExhausted;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MalformedAccessibility {
    #[error("the accessibility tree root node {} is missing", .0.0)]
    MissingRoot(NodeId),
    #[error("accessibility node {} lists missing child {}", parent.0, child.0)]
    DanglingChild { parent: NodeId, child: NodeId },
    #[error("accessibility node {} lists child {} more than once or in a cycle", parent.0, child.0)]
    DuplicateChild { parent: NodeId, child: NodeId },
    #[error("accessibility node {} is unreachable from the root", .0.0)]
    OrphanedNode(NodeId),
    #[error("accessibility node {} references missing target node {}", node.0, target.0)]
    DanglingRelation { node: NodeId, target: NodeId },
    #[error("accessibility node {} has invalid text run lengths", node.0)]
    InvalidTextRun { node: NodeId },
}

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
    #[error("the guest requested surface {0:?}, which already exists")]
    DuplicateSurface(SurfaceId),
    #[error("the guest presented buffer {buffer} of surface {surface:?}, which is out of range")]
    InvalidBuffer { surface: SurfaceId, buffer: u8 },
    #[error(
        "the guest presented buffer {buffer} of surface {surface:?} while the host still holds it"
    )]
    BufferInUse { surface: SurfaceId, buffer: u8 },
    #[error("the guest recolored surface {0:?} with a color encoding incompatible with its format")]
    IncompatibleColor(SurfaceId),
    #[error("every surface generation number is used")]
    SurfaceGenerationsExhausted(#[source] IdsExhausted),
    #[error("the guest sent a scene frame outside an open revision")]
    UnexpectedSceneFrame,
    #[error("the guest sent an accessibility frame outside an open revision")]
    UnexpectedAccessibilityFrame,
    #[error("the guest sent a malformed accessibility tree")]
    InvalidAccessibility(#[source] MalformedAccessibility),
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

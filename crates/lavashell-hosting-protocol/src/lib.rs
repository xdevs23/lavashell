// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod direction;
mod fields;
mod frame;
mod header;
mod hello;
mod list_flow;
mod list_progress;
mod message_reader;
mod message_writer;
mod messages;
mod outbox;
mod reader;
mod version;
mod wire_format;
mod writer;

pub use direction::{GuestToHost, HostToGuest};
pub use fields::{Fields, FieldsDecodeError};
pub use frame::Frame;
pub use hello::{GuestHello, HandshakeError, HelloReader};
pub use list_flow::ListFlow;
pub use list_progress::BaseNotFinished;
pub use message_reader::{MessageReadError, MessageReader};
pub use message_writer::MessageWriter;
pub use messages::{
    AccessibilityChange, AccessibilityHead, AccessibilityRevision, AllocatedSurface,
    AttachmentIndex, DrawnPicture, FocusRequest, FormatModifier, GuestList, GuestMessage,
    GuestRead, GuestViewport, HostFacts, HostMessage, ListPull, ListRead, ListRevision, PictureId,
    PicturePlacement, SceneElement, SceneHead, SceneRevision, StreamedList, SurfaceAnswer,
    SurfaceLayout, SurfaceOutcome, SurfaceRefusal, SurfaceRequest, SurfaceSize, TextInput,
    UpdateBase,
};
pub use outbox::GuestOutgoing;
pub use reader::{FrameReadError, FrameReader};
pub use version::{
    AgreedVersion, PROTOCOL_VERSION, ProtocolVersion, ReversedVersions, SupportedVersions,
    UnsupportedVersion,
};
pub use wire_format::{NumberDomain, RefusedNumber, WireRefusal};
pub use writer::{FrameWriteError, FrameWriter};

#[cfg(test)]
mod tests;

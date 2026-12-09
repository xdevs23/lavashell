// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod attachments;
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
mod non_empty_list;
mod outbox;
mod reader;
mod socket;
mod version;
mod wire_format;
mod writer;

pub use attachments::{AttachmentOutOfOrder, AttachmentSequence, AttachmentsExhausted};
pub use direction::{GuestToHost, HostToGuest, StreamDirection};
pub use fields::{Fields, FieldsDecodeError};
pub use frame::Frame;
pub use hello::{GuestHello, HandshakeError, HelloReader};
pub use list_flow::ListFlow;
pub use list_progress::BaseNotFinished;
pub use message_reader::{MessageReadError, MessageReader};
pub use message_writer::{MessageWriteError, MessageWriter};
pub use messages::{
    AccessibilityChange, AccessibilityControl, AccessibilityHead, AccessibilityRevision,
    AttachmentIndex, ColorEncoding, FixedRate, FocusRequest, FormatListedTwice, FormatModifier,
    ForwardedInput, FrameDue, FrameSequence, GuestDevice, GuestList, GuestMessage, GuestRead,
    GuestViewport, HandedBuffer, HandedSurface, HostFacts, HostMessage, InputSequence,
    InputVerdict, ListPull, ListRead, ListRevision, MOST_BUFFER_PLANES, MOST_HANDED_BUFFERS,
    MonotonicInstant, NonZeroDuration, PlaneLayout, Present, PresentTiming, Presented, Primaries,
    RecolorSurface, RefreshConfig, RefreshSetting, RefreshTarget, Released, RgbFormat,
    SceneElement, SceneHead, SceneRevision, StreamedList, SupportedFormat, SupportedFormats,
    SurfaceAccess, SurfaceAlpha, SurfaceAnswer, SurfaceColor, SurfaceFormat, SurfaceId,
    SurfaceOutcome, SurfacePixels, SurfacePlacement, SurfaceRefusal, SurfaceRequest, SurfaceSize,
    TextInput, Transfer, UpdateBase, YcbcrEncoding, YcbcrFormat, YcbcrModel, YcbcrRange,
};
pub use non_empty_list::{ListLengthOutsideBounds, NonEmptyList};
pub use outbox::{GuestOutgoing, HostMessageKey};
pub use reader::{FrameReadError, FrameReader};
pub use socket::{
    AncillaryUnreadable, AttachedInput, AttachedOutput, AttachedRead, AttachmentsUnmatched,
    SendProgress, SocketReadError, SocketReader, SocketSendError, SocketWriteError, SocketWriter,
};
pub use version::{
    AgreedVersion, PROTOCOL_VERSION, ProtocolVersion, ReversedVersions, SupportedVersions,
    UnsupportedVersion,
};
pub use wire_format::{NumberDomain, RefusedNumber, WireRefusal};
pub use writer::{FrameWriteError, FrameWriter};

#[cfg(test)]
mod tests;

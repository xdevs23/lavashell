// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod guest_script;
mod host_script;
mod surface_seeds;
mod written_guest;

use arbitrary::Arbitrary;
use lavashell_hosting_protocol::{
    AgreedVersion, FrameWriteError, FrameWriter, GuestList, HandshakeError, HostToGuest,
    MessageWriteError, MessageWriter,
};
use lavashell_test_frame_streams::{Encoded, Piece, encode};
use std::num::TryFromIntError;
use surface_seeds::NextAttachment;

pub use guest_script::{
    AccessibilityChangeSeed, GuestMessageSeed, GuestStep, PresentTimingSeed, SceneElementSeed,
    TextSessionSeed,
};
pub use host_script::{
    HandedSurfaceSeed, HostMessageSeed, InputEventSeed, PlaneSeed, TextCommandSeed,
};
pub use surface_seeds::{
    ColorSeed, DurationSeed, EncodingSeed, FormatSeed, PixelsSeed, RefreshSeed, YcbcrSeed,
};
pub use written_guest::{Replaced, WrittenGuest, write_guest};

#[derive(Arbitrary, Debug)]
pub struct CutStream<Sent> {
    pub sent: Sent,
    pub pieces: Vec<Piece>,
}

#[derive(Arbitrary, Debug)]
pub struct Scripts {
    pub guest: Vec<GuestStep>,
    pub host: Vec<HostMessageSeed>,
}

#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    RevisionCount(#[from] TryFromIntError),
    #[error(
        "the {list:?} list flow answers {replaced:?} to a replacement, while the script expects {expected:?}"
    )]
    BaseVerdict {
        list: GuestList,
        expected: Replaced,
        replaced: Replaced,
    },
}

pub struct WrittenHost {
    pub stream: Vec<u8>,
    pub messages: Vec<Encoded>,
}

pub fn write_host(
    agreed: AgreedVersion,
    seeds: &[HostMessageSeed],
) -> Result<WrittenHost, ScriptError> {
    let mut stream = Vec::new();
    let mut writer = MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut stream), agreed);
    let mut messages = Vec::new();
    let mut next_attachment = NextAttachment::FIRST;
    for seed in seeds {
        if let Some(message) = seed.message(next_attachment)
            && let Some(after) = next_attachment.after(message.attachments())
        {
            next_attachment = after;
            messages.push(encode(&message));
            writer.write_message(&message)?;
        }
    }
    drop(writer);
    Ok(WrittenHost { stream, messages })
}

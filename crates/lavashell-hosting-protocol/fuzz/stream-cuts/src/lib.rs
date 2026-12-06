// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod guest_script;
mod host_script;
mod written_guest;

use arbitrary::Arbitrary;
use lavashell_hosting_protocol::{
    AgreedVersion, FrameWriteError, FrameWriter, GuestList, HandshakeError, HostToGuest,
    MessageWriter,
};
use lavashell_test_frame_streams::{Encoded, Piece, encode};
use std::num::TryFromIntError;

pub use guest_script::{
    AccessibilityChangeSeed, GuestMessageSeed, GuestStep, SceneElementSeed, TextSessionSeed,
};
pub use host_script::{HostMessageSeed, InputEventSeed, TextCommandSeed};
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
    for message in seeds.iter().filter_map(HostMessageSeed::message) {
        messages.push(encode(&message));
        writer.write_message(&message)?;
    }
    drop(writer);
    Ok(WrittenHost { stream, messages })
}

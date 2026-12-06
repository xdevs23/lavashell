// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    AgreedVersion, FieldsDecodeError, Frame, FrameReadError, FrameReader, FrameWriteError,
    FrameWriter, PROTOCOL_VERSION, ProtocolVersion, SupportedVersions, UnsupportedVersion,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestHello {
    version: ProtocolVersion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum HostHello {
    Accepted,
    Refused(SupportedVersions),
}

impl GuestHello {
    pub const CURRENT: Self = Self {
        version: PROTOCOL_VERSION,
    };

    #[must_use]
    pub const fn version(self) -> ProtocolVersion {
        self.version
    }

    pub fn write_to(self, frames: &mut FrameWriter<impl Write>) -> Result<(), HandshakeError> {
        frames.write_head(&self).map_err(HandshakeError::Write)
    }

    pub fn answer(
        self,
        frames: &mut FrameWriter<impl Write>,
    ) -> Result<AgreedVersion, HandshakeError> {
        let agreed = SupportedVersions::HOST.agree(self.version);
        let answer = match agreed {
            Ok(_) => HostHello::Accepted,
            Err(UnsupportedVersion { supported, .. }) => HostHello::Refused(supported),
        };
        frames.write_head(&answer).map_err(HandshakeError::Write)?;
        Ok(agreed?)
    }

    fn agree_on(self, answer: HostHello) -> Result<AgreedVersion, HandshakeError> {
        match answer {
            HostHello::Accepted => Ok(SupportedVersions::HOST.agree(self.version)?),
            HostHello::Refused(supported) => Err(HandshakeError::Unsupported(UnsupportedVersion {
                offered: self.version,
                supported,
            })),
        }
    }
}

pub struct HelloReader<R> {
    frames: FrameReader<R>,
    progress: HelloProgress,
}

#[derive(Clone, Copy)]
enum HelloProgress {
    Reading,
    Failed,
}

impl<R: BufRead> HelloReader<R> {
    pub fn new(frames: FrameReader<R>) -> Self {
        Self {
            frames,
            progress: HelloProgress::Reading,
        }
    }

    pub fn read_guest_hello(&mut self) -> Result<GuestHello, HandshakeError> {
        let read = self.read_hello();
        self.latch(read)
    }

    pub fn read_host_answer(
        &mut self,
        offered: GuestHello,
    ) -> Result<AgreedVersion, HandshakeError> {
        let agreed = self
            .read_hello()
            .and_then(|answer| offered.agree_on(answer));
        self.latch(agreed)
    }

    pub fn into_frames(self) -> FrameReader<R> {
        self.frames
    }

    fn read_hello<Hello: DeserializeOwned>(&mut self) -> Result<Hello, HandshakeError> {
        if let HelloProgress::Failed = self.progress {
            return Err(HandshakeError::AfterFailure);
        }
        match self.frames.read_frame().map_err(HandshakeError::Read)? {
            Some(Frame::Head(fields)) => fields.decode().map_err(HandshakeError::Decode),
            Some(Frame::Element(_) | Frame::End) => Err(HandshakeError::NotAHello),
            None => Err(HandshakeError::Ended),
        }
    }

    fn latch<T>(&mut self, read: Result<T, HandshakeError>) -> Result<T, HandshakeError> {
        if let Err(error) = &read
            && !error.waits_for_input()
        {
            self.progress = HelloProgress::Failed;
        }
        read
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HandshakeError {
    #[error("cannot read the hello from the stream")]
    Read(#[source] FrameReadError),
    #[error("cannot decode the hello")]
    Decode(#[source] FieldsDecodeError),
    #[error("the first frame of the stream is not the head of a hello")]
    NotAHello,
    #[error("the stream ended before the hello")]
    Ended,
    #[error("cannot write the hello to the stream")]
    Write(#[source] FrameWriteError),
    #[error(transparent)]
    Unsupported(#[from] UnsupportedVersion),
    #[error("the handshake failed before, so nothing more is read from the stream")]
    AfterFailure,
}

impl HandshakeError {
    #[must_use]
    pub fn waits_for_input(&self) -> bool {
        match self {
            Self::Read(error) => error.waits_for_input(),
            Self::Decode(_)
            | Self::NotAHello
            | Self::Ended
            | Self::Write(_)
            | Self::Unsupported(_)
            | Self::AfterFailure => false,
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only

use super::input::InputFailure;
use super::{AncillaryUnreadable, AttachedInput, AttachmentsUnmatched};
use crate::{
    AgreedVersion, FrameReadError, FrameReader, GuestRead, GuestToHost, HostMessage, HostToGuest,
    MessageReadError, MessageReader, ProtocolVersion, StreamDirection,
};
use std::os::fd::OwnedFd;

pub struct SocketReader<Direction> {
    messages: MessageReader<AttachedInput<Direction>, Direction>,
    state: ReaderState,
}

#[derive(Clone, Copy)]
enum ReaderState {
    Reading,
    Failed,
}

#[derive(Debug)]
pub struct AttachedRead<Read> {
    pub read: Read,
    pub attachments: Vec<OwnedFd>,
}

impl<Direction: StreamDirection> SocketReader<Direction> {
    #[must_use]
    pub fn new(mut frames: FrameReader<AttachedInput<Direction>>, version: AgreedVersion) -> Self {
        frames.input_mut().begin_messages();
        Self {
            messages: MessageReader::new(frames, version),
            state: ReaderState::Reading,
        }
    }

    #[must_use]
    pub fn version(&self) -> ProtocolVersion {
        self.messages.version()
    }

    fn refuse_after_failure(&self) -> Result<(), SocketReadError> {
        match self.state {
            ReaderState::Reading => Ok(()),
            ReaderState::Failed => Err(SocketReadError::AfterFailure),
        }
    }

    fn attach<Read>(
        &mut self,
        read: Result<Option<Read>, MessageReadError>,
        named: impl FnOnce(&Read) -> usize,
    ) -> Result<Option<AttachedRead<Read>>, SocketReadError> {
        let attached = self.claim_attachments(read, named);
        if let Err(error) = &attached
            && !error.waits_for_input()
        {
            self.state = ReaderState::Failed;
        }
        attached
    }

    fn claim_attachments<Read>(
        &mut self,
        read: Result<Option<Read>, MessageReadError>,
        named: impl FnOnce(&Read) -> usize,
    ) -> Result<Option<AttachedRead<Read>>, SocketReadError> {
        let Some(read) = read? else {
            return Ok(None);
        };
        let input = self.messages.frames_mut().input_mut();
        let attachments = input.claim(named(&read))?;
        Ok(Some(AttachedRead { read, attachments }))
    }
}

impl SocketReader<GuestToHost> {
    pub fn read(&mut self) -> Result<Option<AttachedRead<GuestRead>>, SocketReadError> {
        self.refuse_after_failure()?;
        let read = self.messages.read();
        self.attach(read, |read| read.attachments().count())
    }
}

impl SocketReader<HostToGuest> {
    pub fn read(&mut self) -> Result<Option<AttachedRead<HostMessage>>, SocketReadError> {
        self.refuse_after_failure()?;
        let read = self.messages.read();
        self.attach(read, |message| message.attachments().count())
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum SocketReadError {
    #[error("cannot read a message from the socket")]
    Message(#[source] MessageReadError),
    #[error("cannot read the ancillary data that arrived with the stream")]
    Ancillary(#[source] AncillaryUnreadable),
    #[error("the attachments that arrived do not match the frames")]
    Attachments(#[from] AttachmentsUnmatched),
    #[error("the socket failed before, so nothing more is read from it")]
    AfterFailure,
}

impl SocketReadError {
    #[must_use]
    pub fn waits_for_input(&self) -> bool {
        match self {
            Self::Message(error) => error.waits_for_input(),
            Self::Ancillary(_) | Self::Attachments(_) | Self::AfterFailure => false,
        }
    }
}

impl From<MessageReadError> for SocketReadError {
    fn from(error: MessageReadError) -> Self {
        let failure = match &error {
            MessageReadError::Frame(FrameReadError::Read(read)) => InputFailure::carried_by(read),
            _ => None,
        };
        match failure {
            Some(InputFailure::Ancillary(unreadable)) => Self::Ancillary(unreadable),
            Some(InputFailure::Attachments(unmatched)) => Self::Attachments(unmatched),
            None => Self::Message(error),
        }
    }
}

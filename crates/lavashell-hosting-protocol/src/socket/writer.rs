// SPDX-License-Identifier: GPL-3.0-only

use super::{AttachedOutput, SendProgress, SocketSendError};
use crate::{
    AgreedVersion, AttachmentSequence, AttachmentsExhausted, FrameWriteError, FrameWriter,
    GuestMessage, GuestToHost, HostMessage, HostToGuest, ListFlow, MessageWriteError,
    MessageWriter, ProtocolVersion, StreamedList,
};
use std::io;
use std::os::fd::BorrowedFd;

pub struct SocketWriter<Direction> {
    messages: MessageWriter<AttachedOutput, Direction>,
}

impl<Direction> SocketWriter<Direction> {
    #[must_use]
    pub fn new(frames: FrameWriter<AttachedOutput>, version: AgreedVersion) -> Self {
        Self {
            messages: MessageWriter::new(frames, version),
        }
    }

    #[must_use]
    pub fn version(&self) -> ProtocolVersion {
        self.messages.version()
    }

    pub fn send(&mut self) -> Result<SendProgress, SocketWriteError> {
        Ok(self.output().send()?)
    }

    fn output(&mut self) -> &mut AttachedOutput {
        self.messages.frames_mut().output_mut()
    }

    fn write_attached(
        &mut self,
        named: usize,
        attachments: &[BorrowedFd<'_>],
        write: impl FnOnce(
            &mut MessageWriter<AttachedOutput, Direction>,
        ) -> Result<(), MessageWriteError>,
    ) -> Result<SendProgress, SocketWriteError> {
        self.output().refuse_after_failure()?;
        if attachments.len() != named {
            return Err(SocketWriteError::AttachmentCount {
                named,
                supplied: attachments.len(),
            });
        }
        let owned = (attachments.iter())
            .map(BorrowedFd::try_clone_to_owned)
            .collect::<Result<Vec<_>, _>>()
            .map_err(SocketWriteError::Duplicate)?;
        let frame_start = self.output().queued_length();
        write(&mut self.messages)?;
        let output = self.output();
        let frame_end = output.queued_length();
        output.attach(frame_start..frame_end, owned);
        self.send()
    }
}

impl SocketWriter<GuestToHost> {
    pub fn write_message(
        &mut self,
        message: GuestMessage,
        attachments: &[BorrowedFd<'_>],
    ) -> Result<SendProgress, SocketWriteError> {
        let named = message.attachments().count();
        self.write_attached(named, attachments, |messages| {
            messages.write_message(message)
        })
    }

    pub fn write_list<Head: StreamedList, Elements: Iterator<Item = Head::Element>>(
        &mut self,
        flow: &mut ListFlow<Head, Elements>,
    ) -> Result<SendProgress, SocketWriteError> {
        self.output().refuse_after_failure()?;
        flow.write_to(&mut self.messages)
            .map_err(SocketWriteError::List)?;
        self.send()
    }
}

impl SocketWriter<HostToGuest> {
    pub fn write_message(
        &mut self,
        message: &HostMessage,
        attachments: &[BorrowedFd<'_>],
    ) -> Result<SendProgress, SocketWriteError> {
        let named = message.attachments().count();
        self.write_attached(named, attachments, |messages| {
            messages.write_message(message)
        })
    }

    pub fn write_with_attachments(
        &mut self,
        attachments: &[BorrowedFd<'_>],
        build: impl FnOnce(&mut AttachmentSequence) -> Result<HostMessage, AttachmentsExhausted>,
    ) -> Result<SendProgress, SocketWriteError> {
        let mut sequence = self.messages.attachments();
        let message = build(&mut sequence)?;
        self.write_message(&message, attachments)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SocketWriteError {
    #[error("a message names {named} attachments, while {supplied} were supplied")]
    AttachmentCount { named: usize, supplied: usize },
    #[error("every outgoing attachment index is used")]
    AttachmentsExhausted(#[from] AttachmentsExhausted),
    #[error("cannot duplicate an attachment to queue it")]
    Duplicate(#[source] io::Error),
    #[error("cannot write a message")]
    Message(#[from] MessageWriteError),
    #[error("cannot write a batch of a list")]
    List(#[source] FrameWriteError),
    #[error("cannot send queued frames")]
    Send(#[from] SocketSendError),
}

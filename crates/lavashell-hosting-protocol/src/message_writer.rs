// SPDX-License-Identifier: GPL-3.0-only

use crate::attachments::AttachmentSequence;
use crate::messages::GuestHead;
use crate::messages::list::ListHead;
use crate::writer::EncodedElement;
use crate::{
    AgreedVersion, AttachmentOutOfOrder, FrameWriteError, FrameWriter, GuestMessage, GuestToHost,
    HostMessage, HostToGuest, ProtocolVersion, StreamedList,
};
use serde::Serialize;
use std::io::Write;
use std::marker::PhantomData;

pub struct MessageWriter<W, Direction> {
    frames: FrameWriter<W>,
    version: AgreedVersion,
    attachments: AttachmentSequence,
    direction: PhantomData<Direction>,
}

impl<W: Write, Direction> MessageWriter<W, Direction> {
    pub fn new(frames: FrameWriter<W>, version: AgreedVersion) -> Self {
        Self {
            frames,
            version,
            attachments: AttachmentSequence::new(),
            direction: PhantomData,
        }
    }

    #[must_use]
    pub fn version(&self) -> ProtocolVersion {
        self.version.version()
    }

    pub(crate) fn frames_mut(&mut self) -> &mut FrameWriter<W> {
        &mut self.frames
    }

    pub(crate) fn attachments(&self) -> AttachmentSequence {
        self.attachments
    }

    fn write_head_advancing(
        &mut self,
        advanced: AttachmentSequence,
        head: &impl Serialize,
    ) -> Result<(), MessageWriteError> {
        self.version.write_head(&mut self.frames, head)?;
        self.attachments = advanced;
        Ok(())
    }
}

impl<W: Write> MessageWriter<W, GuestToHost> {
    pub fn write_message(&mut self, message: GuestMessage) -> Result<(), MessageWriteError> {
        let advanced = self.attachments.after(message.attachments())?;
        self.write_head_advancing(advanced, &GuestHead::Message(message))
    }

    pub(crate) fn write_list_head<Head: StreamedList>(
        &mut self,
        head: ListHead<Head>,
        into_guest_head: fn(ListHead<Head>) -> GuestHead,
    ) -> Result<(), FrameWriteError> {
        self.version
            .write_head(&mut self.frames, &into_guest_head(head))
    }

    pub(crate) fn encode_element<Head: StreamedList>(
        &mut self,
        element: &Head::Element,
    ) -> Result<EncodedElement, FrameWriteError> {
        self.version.encode_element(&mut self.frames, element)
    }

    pub(crate) fn write_element(&mut self, element: EncodedElement) -> Result<(), FrameWriteError> {
        self.frames.write_encoded_element(element)
    }

    pub(crate) fn write_batch_end(&mut self) -> Result<(), FrameWriteError> {
        self.frames.write_end()
    }
}

impl<W: Write> MessageWriter<W, HostToGuest> {
    pub fn write_message(&mut self, message: &HostMessage) -> Result<(), MessageWriteError> {
        let advanced = self.attachments.after(message.attachments())?;
        self.write_head_advancing(advanced, message)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MessageWriteError {
    #[error("cannot write the frame of a message")]
    Frame(#[from] FrameWriteError),
    #[error("an attachment of a message breaks the order of attachments")]
    AttachmentOutOfOrder(#[from] AttachmentOutOfOrder),
}

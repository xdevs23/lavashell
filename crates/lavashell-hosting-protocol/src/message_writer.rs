// SPDX-License-Identifier: GPL-3.0-only

use crate::messages::GuestHead;
use crate::messages::list::ListHead;
use crate::writer::EncodedElement;
use crate::{
    AgreedVersion, FrameWriteError, FrameWriter, GuestMessage, GuestToHost, HostMessage,
    HostToGuest, ProtocolVersion, StreamedList,
};
use std::io::Write;
use std::marker::PhantomData;

pub struct MessageWriter<W, Direction> {
    frames: FrameWriter<W>,
    version: AgreedVersion,
    direction: PhantomData<Direction>,
}

impl<W: Write, Direction> MessageWriter<W, Direction> {
    pub fn new(frames: FrameWriter<W>, version: AgreedVersion) -> Self {
        Self {
            frames,
            version,
            direction: PhantomData,
        }
    }

    #[must_use]
    pub fn version(&self) -> ProtocolVersion {
        self.version.version()
    }
}

impl<W: Write> MessageWriter<W, GuestToHost> {
    pub fn write_message(&mut self, message: GuestMessage) -> Result<(), FrameWriteError> {
        self.version
            .write_head(&mut self.frames, &GuestHead::Message(message))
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
    pub fn write_message(&mut self, message: &HostMessage) -> Result<(), FrameWriteError> {
        self.version.write_head(&mut self.frames, message)
    }
}

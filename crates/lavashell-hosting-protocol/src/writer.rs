// SPDX-License-Identifier: GPL-3.0-only

use crate::WireRefusal;
use crate::header::{FrameKind, Header};
use crate::wire_format::{self, WireEncodeError};
use serde::Serialize;
use std::io::{self, Write};
use std::mem;

pub struct FrameWriter<W> {
    output: W,
    stream: Stream,
    header: Vec<u8>,
    payload: Vec<u8>,
    spare_payload: Vec<u8>,
}

#[derive(Clone, Copy)]
enum Stream {
    Writable,
    Broken,
}

pub(crate) struct EncodedElement(Vec<u8>);

impl<W: Write> FrameWriter<W> {
    pub fn new(output: W) -> Self {
        Self {
            output,
            stream: Stream::Writable,
            header: Vec::new(),
            payload: Vec::new(),
            spare_payload: Vec::new(),
        }
    }

    pub(crate) fn output_mut(&mut self) -> &mut W {
        &mut self.output
    }

    pub(crate) fn write_end(&mut self) -> Result<(), FrameWriteError> {
        self.payload.clear();
        self.write_payload(FrameKind::End)
    }

    pub(crate) fn write_head(&mut self, fields: &impl Serialize) -> Result<(), FrameWriteError> {
        self.payload = encode_fields(fields, mem::take(&mut self.payload))?;
        self.write_payload(FrameKind::Head)
    }

    pub(crate) fn encode_element(
        &mut self,
        fields: &impl Serialize,
    ) -> Result<EncodedElement, FrameWriteError> {
        encode_fields(fields, mem::take(&mut self.spare_payload)).map(EncodedElement)
    }

    pub(crate) fn write_encoded_element(
        &mut self,
        element: EncodedElement,
    ) -> Result<(), FrameWriteError> {
        self.spare_payload = mem::replace(&mut self.payload, element.0);
        self.write_payload(FrameKind::Element)
    }

    fn write_payload(&mut self, kind: FrameKind) -> Result<(), FrameWriteError> {
        if let Stream::Broken = self.stream {
            return Err(FrameWriteError::AfterFailure);
        }
        let header = Header {
            kind,
            payload_length: self.payload.len(),
        };
        self.header = header
            .encode(mem::take(&mut self.header))
            .map_err(FrameWriteError::Encode)?;
        let sent = self.send_frame();
        if sent.is_err() {
            self.stream = Stream::Broken;
        }
        sent.map_err(FrameWriteError::Write)
    }

    fn send_frame(&mut self) -> io::Result<()> {
        self.output.write_all(&self.header)?;
        self.output.write_all(&self.payload)?;
        self.output.flush()
    }
}

fn encode_fields(
    fields: &impl Serialize,
    reused_buffer: Vec<u8>,
) -> Result<Vec<u8>, FrameWriteError> {
    wire_format::encode(fields, reused_buffer).map_err(|error| match error {
        WireEncodeError::Encode(error) => FrameWriteError::Encode(error),
        WireEncodeError::Refused(refusal) => FrameWriteError::Refused(refusal),
    })
}

#[derive(Debug, thiserror::Error)]
pub enum FrameWriteError {
    #[error("cannot encode a frame")]
    Encode(#[source] postcard::Error),
    #[error("the fields of a frame break the wire format")]
    Refused(#[source] WireRefusal),
    #[error("cannot write a frame to the stream")]
    Write(#[source] io::Error),
    #[error("a frame failed to reach the stream before, so nothing more is written to it")]
    AfterFailure,
}

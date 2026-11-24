// SPDX-License-Identifier: GPL-3.0-only

use crate::fields::encode_fields;
use crate::header::{FrameKind, Header};
use serde::Serialize;
use std::io::{self, Write};
use std::mem;

pub struct FrameWriter<W> {
    output: W,
    header: Vec<u8>,
    payload: Vec<u8>,
}

impl<W: Write> FrameWriter<W> {
    pub fn new(output: W) -> Self {
        Self {
            output,
            header: Vec::new(),
            payload: Vec::new(),
        }
    }

    pub fn write_head(&mut self, fields: &impl Serialize) -> Result<(), FrameWriteError> {
        self.write_fields(FrameKind::Head, fields)
    }

    pub fn write_element(&mut self, fields: &impl Serialize) -> Result<(), FrameWriteError> {
        self.write_fields(FrameKind::Element, fields)
    }

    pub fn write_end(&mut self) -> Result<(), FrameWriteError> {
        self.payload.clear();
        self.write_frame(FrameKind::End)
    }

    fn write_fields(
        &mut self,
        kind: FrameKind,
        fields: &impl Serialize,
    ) -> Result<(), FrameWriteError> {
        self.payload =
            encode_fields(fields, mem::take(&mut self.payload)).map_err(FrameWriteError::Encode)?;
        self.write_frame(kind)
    }

    fn write_frame(&mut self, kind: FrameKind) -> Result<(), FrameWriteError> {
        let header = Header {
            kind,
            payload_length: self.payload.len(),
        };
        self.header = header
            .encode(mem::take(&mut self.header))
            .map_err(FrameWriteError::Encode)?;
        self.send_frame().map_err(FrameWriteError::Write)
    }

    fn send_frame(&mut self) -> io::Result<()> {
        self.output.write_all(&self.header)?;
        self.output.write_all(&self.payload)?;
        self.output.flush()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FrameWriteError {
    #[error("cannot encode a frame")]
    Encode(#[source] postcard::Error),
    #[error("cannot write a frame to the stream")]
    Write(#[source] io::Error),
}

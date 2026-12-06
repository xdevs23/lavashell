// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_hosting_protocol::{Frame, FrameReadError, FrameReader};
use serde::Serialize;
use std::io::{self, BufRead, Read};
use std::slice;

mod messages;

pub use messages::{
    Encoded, GuestSend, GuestStreamError, Received, ReceivedGuestRead, ReceivedList,
    agree_in_memory, encode, receive_guest_reads, receive_host_messages, whole_list,
    write_guest_stream,
};

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
pub enum MessagePart<Payload> {
    Head(Payload),
    Element(Payload),
    End,
}

const HEAD_KIND: u8 = 0;
const ELEMENT_KIND: u8 = 1;
const END_KIND: u8 = 2;

impl<Payload: Serialize> MessagePart<Payload> {
    fn write_to(&self, stream: &mut Vec<u8>) -> Result<(), postcard::Error> {
        match self {
            Self::Head(payload) => write_payload_frame(stream, HEAD_KIND, payload),
            Self::Element(payload) => write_payload_frame(stream, ELEMENT_KIND, payload),
            Self::End => {
                stream.push(END_KIND);
                Ok(())
            }
        }
    }
}

fn write_payload_frame(
    stream: &mut Vec<u8>,
    kind: u8,
    payload: &impl Serialize,
) -> Result<(), postcard::Error> {
    let payload = postcard::to_allocvec(payload)?;
    stream.push(kind);
    stream.extend(postcard::to_allocvec(&payload.len())?);
    stream.extend(payload);
    Ok(())
}

pub fn write_stream<Payload: Serialize>(
    parts: &[MessagePart<Payload>],
) -> Result<Vec<u8>, postcard::Error> {
    let mut stream = Vec::new();
    for part in parts {
        part.write_to(&mut stream)?;
    }
    Ok(stream)
}

pub fn read_frame_after_pauses<R: BufRead>(
    reader: &mut FrameReader<R>,
    check: impl FnOnce(Result<Option<Frame<'_>>, FrameReadError>),
) {
    loop {
        match reader.read_frame() {
            Err(FrameReadError::Read(error))
                if error.kind() == Interruption::Pause.error_kind() => {}
            read => return check(read),
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
pub enum Interruption {
    Pause,
    Signal,
}

impl Interruption {
    fn error_kind(self) -> io::ErrorKind {
        match self {
            Self::Pause => io::ErrorKind::WouldBlock,
            Self::Signal => io::ErrorKind::Interrupted,
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
pub struct Piece {
    pub arrives_after: Interruption,
    pub length: u16,
}

pub struct PausingStream<'sent> {
    arrived: &'sent [u8],
    unsent: &'sent [u8],
    pieces: slice::Iter<'sent, Piece>,
}

impl<'sent> PausingStream<'sent> {
    #[must_use]
    pub fn new(sent: &'sent [u8], pieces: &'sent [Piece]) -> Self {
        Self {
            arrived: &[],
            unsent: sent,
            pieces: pieces.iter(),
        }
    }
}

impl Read for PausingStream<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(buffer)?;
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for PausingStream<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.arrived.is_empty() {
            if let Some(piece) = self.pieces.next() {
                let length = usize::from(piece.length).min(self.unsent.len());
                (self.arrived, self.unsent) = self.unsent.split_at(length);
                return Err(piece.arrives_after.error_kind().into());
            }
            (self.arrived, self.unsent) = (self.unsent, &[]);
        }
        Ok(self.arrived)
    }

    fn consume(&mut self, amount: usize) {
        self.arrived = &self.arrived[amount..];
    }
}

#[cfg(test)]
mod tests;

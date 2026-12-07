// SPDX-License-Identifier: GPL-3.0-only

use crate::header::Header;
use crate::{Fields, Frame};
use std::io::{self, BufRead};

pub struct FrameReader<R> {
    input: R,
    frame: Vec<u8>,
}

enum Progress {
    InHeader,
    InPayload { missing: usize },
    Whole { header: Header, header_size: usize },
}

impl<R: BufRead> FrameReader<R> {
    pub fn new(input: R) -> Self {
        Self {
            input,
            frame: Vec::new(),
        }
    }

    pub fn read_frame(&mut self) -> Result<Option<Frame<'_>>, FrameReadError> {
        if let Progress::Whole { .. } = self.progress()? {
            self.frame.clear();
        }
        loop {
            let missing = match self.progress()? {
                Progress::Whole {
                    header,
                    header_size,
                } => return Ok(Some(header.kind.frame(Fields(&self.frame[header_size..])))),
                Progress::InHeader => 1,
                Progress::InPayload { missing } => missing,
            };
            if self.receive(missing).map_err(FrameReadError::Read)? == 0 {
                return if self.frame.is_empty() {
                    Ok(None)
                } else {
                    Err(FrameReadError::Read(io::ErrorKind::UnexpectedEof.into()))
                };
            }
        }
    }

    pub(crate) fn input_mut(&mut self) -> &mut R {
        &mut self.input
    }

    fn progress(&self) -> Result<Progress, FrameReadError> {
        let Some((header, header_size)) = Header::decode(&self.frame)? else {
            return Ok(Progress::InHeader);
        };
        Ok(
            match header.payload_length - (self.frame.len() - header_size) {
                0 => Progress::Whole {
                    header,
                    header_size,
                },
                missing => Progress::InPayload { missing },
            },
        )
    }

    fn receive(&mut self, wanted: usize) -> io::Result<usize> {
        loop {
            let available = match self.input.fill_buf() {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                available => available?,
            };
            let count = available.len().min(wanted);
            self.frame.extend_from_slice(&available[..count]);
            self.input.consume(count);
            return Ok(count);
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FrameReadError {
    #[error("cannot read a frame from the stream")]
    Read(#[source] io::Error),
    #[error("a frame has the unknown kind {0}")]
    UnknownKind(u8),
    #[error("cannot decode the payload length of a frame")]
    PayloadLength(#[source] postcard::Error),
    #[error(
        "the payload length of a frame takes {written_bytes} bytes, while its shortest form takes {shortest_bytes}"
    )]
    PayloadLengthNotShortest {
        written_bytes: usize,
        shortest_bytes: usize,
    },
}

impl FrameReadError {
    #[must_use]
    pub fn waits_for_input(&self) -> bool {
        matches!(self, Self::Read(error) if error.kind() == io::ErrorKind::WouldBlock)
    }
}

impl PartialEq for FrameReadError {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Read(error), Self::Read(other)) => error.kind() == other.kind(),
            (Self::UnknownKind(byte), Self::UnknownKind(other)) => byte == other,
            (Self::PayloadLength(error), Self::PayloadLength(other)) => error == other,
            (
                Self::PayloadLengthNotShortest {
                    written_bytes,
                    shortest_bytes,
                },
                Self::PayloadLengthNotShortest {
                    written_bytes: other_written_bytes,
                    shortest_bytes: other_shortest_bytes,
                },
            ) => written_bytes == other_written_bytes && shortest_bytes == other_shortest_bytes,
            (
                Self::Read(_)
                | Self::UnknownKind(_)
                | Self::PayloadLength(_)
                | Self::PayloadLengthNotShortest { .. },
                _,
            ) => false,
        }
    }
}

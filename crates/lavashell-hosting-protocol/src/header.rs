// SPDX-License-Identifier: GPL-3.0-only

use crate::{Fields, Frame, FrameReadError};
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum FrameKind {
        Head,
        Element,
        End,
    }

    const ALL;
}

impl FrameKind {
    const fn wire_byte(self) -> u8 {
        match self {
            Self::Head => 0,
            Self::Element => 1,
            Self::End => 2,
        }
    }

    fn of_wire_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.wire_byte() == byte)
    }

    const fn has_payload(self) -> bool {
        match self {
            Self::Head | Self::Element => true,
            Self::End => false,
        }
    }

    pub(crate) fn frame(self, payload: Fields<'_>) -> Frame<'_> {
        match self {
            Self::Head => Frame::Head(payload),
            Self::Element => Frame::Element(payload),
            Self::End => Frame::End,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Header {
    pub(crate) kind: FrameKind,
    pub(crate) payload_length: usize,
}

impl Header {
    pub(crate) fn encode(self, mut reused_buffer: Vec<u8>) -> Result<Vec<u8>, postcard::Error> {
        reused_buffer.clear();
        reused_buffer.push(self.kind.wire_byte());
        if self.kind.has_payload() {
            postcard::to_extend(&self.payload_length, reused_buffer)
        } else {
            Ok(reused_buffer)
        }
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Option<(Self, usize)>, FrameReadError> {
        let Some((&byte, after_kind)) = bytes.split_first() else {
            return Ok(None);
        };
        let kind = FrameKind::of_wire_byte(byte).ok_or(FrameReadError::UnknownKind(byte))?;
        let decoded_length = if kind.has_payload() {
            take_payload_length(after_kind)?
        } else {
            Some((0, after_kind))
        };
        Ok(decoded_length.map(|(payload_length, payload)| {
            (
                Self {
                    kind,
                    payload_length,
                },
                bytes.len() - payload.len(),
            )
        }))
    }
}

fn take_payload_length(bytes: &[u8]) -> Result<Option<(usize, &[u8])>, FrameReadError> {
    let (payload_length, payload) = match postcard::take_from_bytes(bytes) {
        Ok(decoded) => decoded,
        Err(postcard::Error::DeserializeUnexpectedEnd) => return Ok(None),
        Err(error) => return Err(FrameReadError::PayloadLength(error)),
    };
    let written_bytes = bytes.len() - payload.len();
    let shortest_bytes = postcard::experimental::serialized_size(&payload_length)
        .map_err(FrameReadError::PayloadLength)?;
    if written_bytes == shortest_bytes {
        Ok(Some((payload_length, payload)))
    } else {
        Err(FrameReadError::PayloadLengthNotShortest {
            written_bytes,
            shortest_bytes,
        })
    }
}

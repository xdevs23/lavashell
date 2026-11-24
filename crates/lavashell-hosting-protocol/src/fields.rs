// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields<'frame>(pub(crate) &'frame [u8]);

impl<'frame> Fields<'frame> {
    pub fn decode<T: Deserialize<'frame>>(self) -> Result<T, FieldsDecodeError> {
        let (fields, trailing) =
            postcard::take_from_bytes(self.0).map_err(FieldsDecodeError::Decode)?;
        match trailing.len() {
            0 => Ok(fields),
            count => Err(FieldsDecodeError::TrailingBytes { count }),
        }
    }
}

pub(crate) fn encode_fields(
    fields: &impl Serialize,
    mut reused_buffer: Vec<u8>,
) -> Result<Vec<u8>, postcard::Error> {
    reused_buffer.clear();
    postcard::to_extend(fields, reused_buffer)
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum FieldsDecodeError {
    #[error("cannot decode the fields of a frame")]
    Decode(#[source] postcard::Error),
    #[error("{count} bytes follow the fields of a frame")]
    TrailingBytes { count: usize },
}

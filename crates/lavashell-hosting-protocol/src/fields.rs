// SPDX-License-Identifier: GPL-3.0-only

use crate::WireRefusal;
use crate::wire_format::{self, WireDecodeError};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields<'frame>(pub(crate) &'frame [u8]);

impl<'frame> Fields<'frame> {
    pub(crate) fn decode<T: Deserialize<'frame>>(self) -> Result<T, FieldsDecodeError> {
        let (fields, trailing) = wire_format::decode(self.0).map_err(|error| match error {
            WireDecodeError::Decode(error) => FieldsDecodeError::Decode(error),
            WireDecodeError::Refused(refusal) => FieldsDecodeError::Refused(refusal),
        })?;
        match trailing.len() {
            0 => Ok(fields),
            count => Err(FieldsDecodeError::TrailingBytes { count }),
        }
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum FieldsDecodeError {
    #[error("cannot decode the fields of a frame")]
    Decode(#[source] postcard::Error),
    #[error("the fields of a frame break the wire format")]
    Refused(#[source] WireRefusal),
    #[error("{count} bytes follow the fields of a frame")]
    TrailingBytes { count: usize },
}

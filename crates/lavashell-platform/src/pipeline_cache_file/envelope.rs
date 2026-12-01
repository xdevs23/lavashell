// SPDX-License-Identifier: GPL-3.0-only
use crc32::crc32;
use std::io::{self, Read, Write};
use std::num::TryFromIntError;

mod crc32;

const SIGNATURE: [u8; 8] = *b"PLCACHE\0";
const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PipelineCacheFileDefect {
    #[error("the file ends inside its header")]
    TruncatedHeader,
    #[error("the file does not start with the signature of a pipeline cache file")]
    UnknownSignature,
    #[error("the file has format version {found}, which this build does not read")]
    UnsupportedVersion { found: u32 },
    #[error("the body has {found} bytes, but the header declares {declared} bytes")]
    BodyLengthMismatch { declared: u64, found: usize },
    #[error("the body has checksum {computed:#010x}, but the header declares {declared:#010x}")]
    ChecksumMismatch { declared: u32, computed: u32 },
}

pub(super) enum EnvelopeReadFailure {
    Io(io::Error),
    Defect(PipelineCacheFileDefect),
}

pub(super) struct EnvelopeHeader {
    body_length: u64,
    body_checksum: u32,
}

impl EnvelopeHeader {
    pub(super) fn describing(body: &[u8]) -> Result<Self, TryFromIntError> {
        Ok(Self {
            body_length: u64::try_from(body.len())?,
            body_checksum: crc32(body),
        })
    }

    pub(super) fn write_to(&self, writer: &mut impl Write) -> io::Result<()> {
        writer.write_all(&SIGNATURE)?;
        writer.write_all(&FORMAT_VERSION.to_le_bytes())?;
        writer.write_all(&self.body_checksum.to_le_bytes())?;
        writer.write_all(&self.body_length.to_le_bytes())
    }

    fn read_from(reader: &mut impl Read) -> Result<Self, EnvelopeReadFailure> {
        if read_header_field(reader)? != SIGNATURE {
            return Err(EnvelopeReadFailure::Defect(
                PipelineCacheFileDefect::UnknownSignature,
            ));
        }
        let version = u32::from_le_bytes(read_header_field(reader)?);
        if version != FORMAT_VERSION {
            return Err(EnvelopeReadFailure::Defect(
                PipelineCacheFileDefect::UnsupportedVersion { found: version },
            ));
        }
        let body_checksum = u32::from_le_bytes(read_header_field(reader)?);
        let body_length = u64::from_le_bytes(read_header_field(reader)?);
        Ok(Self {
            body_length,
            body_checksum,
        })
    }

    fn verify(&self, body: &[u8]) -> Result<(), PipelineCacheFileDefect> {
        if usize::try_from(self.body_length).ok() != Some(body.len()) {
            return Err(PipelineCacheFileDefect::BodyLengthMismatch {
                declared: self.body_length,
                found: body.len(),
            });
        }
        let computed = crc32(body);
        if computed != self.body_checksum {
            return Err(PipelineCacheFileDefect::ChecksumMismatch {
                declared: self.body_checksum,
                computed,
            });
        }
        Ok(())
    }
}

pub(super) fn read_verified_body(reader: &mut impl Read) -> Result<Vec<u8>, EnvelopeReadFailure> {
    let header = EnvelopeHeader::read_from(reader)?;
    let mut body = Vec::new();
    let _length_is_checked_against_the_header =
        (reader.read_to_end(&mut body)).map_err(EnvelopeReadFailure::Io)?;
    header.verify(&body).map_err(EnvelopeReadFailure::Defect)?;
    Ok(body)
}

fn read_header_field<const LENGTH: usize>(
    reader: &mut impl Read,
) -> Result<[u8; LENGTH], EnvelopeReadFailure> {
    let mut field = [0; LENGTH];
    reader.read_exact(&mut field).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            EnvelopeReadFailure::Defect(PipelineCacheFileDefect::TruncatedHeader)
        } else {
            EnvelopeReadFailure::Io(error)
        }
    })?;
    Ok(field)
}

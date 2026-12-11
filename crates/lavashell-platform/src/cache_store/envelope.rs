// SPDX-License-Identifier: GPL-3.0-only
use crc32::crc32;
use std::num::TryFromIntError;

mod crc32;

const SIGNATURE: [u8; 8] = *b"PLCACHE\0";
const FORMAT_VERSION: u32 = 1;
const HEADER_LEN: usize = SIGNATURE.len() + size_of::<u32>() + size_of::<u32>() + size_of::<u64>();

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CacheDefect {
    #[error("the cache entry ends inside its header")]
    TruncatedHeader,
    #[error("the cache entry does not start with the signature of a cache entry")]
    UnknownSignature,
    #[error("the cache entry has format version {found}, which this build does not read")]
    UnsupportedVersion { found: u32 },
    #[error("the body has {found} bytes, but the header declares {declared} bytes")]
    BodyLengthMismatch { declared: u64, found: usize },
    #[error("the body has checksum {computed:#010x}, but the header declares {declared:#010x}")]
    ChecksumMismatch { declared: u32, computed: u32 },
}

struct EnvelopeHeader {
    body_length: u64,
    body_checksum: u32,
}

impl EnvelopeHeader {
    fn describing(body: &[u8]) -> Result<Self, TryFromIntError> {
        Ok(Self {
            body_length: u64::try_from(body.len())?,
            body_checksum: crc32(body),
        })
    }

    fn write_to(&self, buffer: &mut Vec<u8>) {
        buffer.extend_from_slice(&SIGNATURE);
        buffer.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        buffer.extend_from_slice(&self.body_checksum.to_le_bytes());
        buffer.extend_from_slice(&self.body_length.to_le_bytes());
    }

    fn read_from(bytes: &mut &[u8]) -> Result<Self, CacheDefect> {
        if take_header_field(bytes)? != SIGNATURE {
            return Err(CacheDefect::UnknownSignature);
        }
        let version = u32::from_le_bytes(take_header_field(bytes)?);
        if version != FORMAT_VERSION {
            return Err(CacheDefect::UnsupportedVersion { found: version });
        }
        let body_checksum = u32::from_le_bytes(take_header_field(bytes)?);
        let body_length = u64::from_le_bytes(take_header_field(bytes)?);
        Ok(Self {
            body_length,
            body_checksum,
        })
    }

    fn verify(&self, body: &[u8]) -> Result<(), CacheDefect> {
        if usize::try_from(self.body_length).ok() != Some(body.len()) {
            return Err(CacheDefect::BodyLengthMismatch {
                declared: self.body_length,
                found: body.len(),
            });
        }
        let computed = crc32(body);
        if computed != self.body_checksum {
            return Err(CacheDefect::ChecksumMismatch {
                declared: self.body_checksum,
                computed,
            });
        }
        Ok(())
    }
}

pub(super) fn seal_body(body: &[u8]) -> Result<Vec<u8>, TryFromIntError> {
    let header = EnvelopeHeader::describing(body)?;
    let mut framed = Vec::with_capacity(HEADER_LEN.saturating_add(body.len()));
    header.write_to(&mut framed);
    framed.extend_from_slice(body);
    Ok(framed)
}

pub(super) fn open_verified_body(mut stored: Vec<u8>) -> Result<Vec<u8>, CacheDefect> {
    let mut bytes = stored.as_slice();
    let header = EnvelopeHeader::read_from(&mut bytes)?;
    header.verify(bytes)?;
    drop(stored.drain(..HEADER_LEN));
    Ok(stored)
}

fn take_header_field<const LENGTH: usize>(bytes: &mut &[u8]) -> Result<[u8; LENGTH], CacheDefect> {
    let (&field, rest) = bytes
        .split_first_chunk::<LENGTH>()
        .ok_or(CacheDefect::TruncatedHeader)?;
    *bytes = rest;
    Ok(field)
}

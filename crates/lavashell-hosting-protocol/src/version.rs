// SPDX-License-Identifier: GPL-3.0-only

use crate::writer::EncodedElement;
use crate::{Fields, FieldsDecodeError, FrameWriteError, FrameWriter};
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::Write;
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProtocolVersion(NonZeroU32);

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum ImplementedVersion {
        V1,
    }

    const ALL;
}

impl ImplementedVersion {
    pub(crate) const CURRENT: Self = Self::V1;

    const fn number(self) -> ProtocolVersion {
        match self {
            Self::V1 => ProtocolVersion(NonZeroU32::MIN),
        }
    }

    fn of_number(number: ProtocolVersion) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|version| version.number() == number)
    }
}

pub const PROTOCOL_VERSION: ProtocolVersion = ImplementedVersion::CURRENT.number();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "VersionRange")]
pub struct SupportedVersions {
    oldest: ProtocolVersion,
    newest: ProtocolVersion,
}

#[derive(Deserialize)]
#[serde(rename = "SupportedVersions")]
struct VersionRange {
    oldest: ProtocolVersion,
    newest: ProtocolVersion,
}

impl TryFrom<VersionRange> for SupportedVersions {
    type Error = ReversedVersions;

    fn try_from(range: VersionRange) -> Result<Self, ReversedVersions> {
        if range.oldest <= range.newest {
            Ok(Self {
                oldest: range.oldest,
                newest: range.newest,
            })
        } else {
            Err(ReversedVersions {
                oldest: range.oldest,
                newest: range.newest,
            })
        }
    }
}

impl SupportedVersions {
    pub const HOST: Self = Self::of(&ImplementedVersion::ALL);

    const fn of(versions: &[ImplementedVersion]) -> Self {
        let mut oldest = PROTOCOL_VERSION;
        let mut newest = PROTOCOL_VERSION;
        let mut index = 0;
        while index < versions.len() {
            let number = versions[index].number();
            if number.0.get() < oldest.0.get() {
                oldest = number;
            }
            if number.0.get() > newest.0.get() {
                newest = number;
            }
            index += 1;
        }
        Self { oldest, newest }
    }

    #[must_use]
    pub const fn oldest(self) -> ProtocolVersion {
        self.oldest
    }

    #[must_use]
    pub const fn newest(self) -> ProtocolVersion {
        self.newest
    }

    pub(crate) fn agree(
        self,
        offered: ProtocolVersion,
    ) -> Result<AgreedVersion, UnsupportedVersion> {
        ImplementedVersion::of_number(offered)
            .map(AgreedVersion)
            .ok_or(UnsupportedVersion {
                offered,
                supported: self,
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgreedVersion(ImplementedVersion);

impl AgreedVersion {
    #[must_use]
    pub fn version(self) -> ProtocolVersion {
        self.0.number()
    }

    pub(crate) fn decode<'frame, T: Deserialize<'frame>>(
        self,
        fields: Fields<'frame>,
    ) -> Result<T, FieldsDecodeError> {
        match self.0 {
            ImplementedVersion::V1 => fields.decode(),
        }
    }

    pub(crate) fn write_head(
        self,
        frames: &mut FrameWriter<impl Write>,
        head: &impl Serialize,
    ) -> Result<(), FrameWriteError> {
        match self.0 {
            ImplementedVersion::V1 => frames.write_head(head),
        }
    }

    pub(crate) fn encode_element(
        self,
        frames: &mut FrameWriter<impl Write>,
        element: &impl Serialize,
    ) -> Result<EncodedElement, FrameWriteError> {
        match self.0 {
            ImplementedVersion::V1 => frames.encode_element(element),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "the guest speaks protocol version {offered}, and the host supports versions {} to {}",
    supported.oldest,
    supported.newest
)]
pub struct UnsupportedVersion {
    pub offered: ProtocolVersion,
    pub supported: SupportedVersions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the oldest supported version {oldest} is newer than the newest one {newest}")]
pub struct ReversedVersions {
    pub oldest: ProtocolVersion,
    pub newest: ProtocolVersion,
}

#[cfg(test)]
mod tests;

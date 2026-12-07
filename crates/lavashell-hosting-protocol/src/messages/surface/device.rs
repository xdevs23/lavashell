// SPDX-License-Identifier: GPL-3.0-only

use crate::{FormatModifier, SurfaceFormat};
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestDevice {
    pub render_node: Option<u64>,
    pub formats: SupportedFormats,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportedFormat {
    pub format: SurfaceFormat,
    pub modifiers: Vec<FormatModifier>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SupportedFormats {
    formats: Vec<SupportedFormat>,
}

impl SupportedFormats {
    pub fn try_new(
        formats: impl IntoIterator<Item = SupportedFormat>,
    ) -> Result<Self, FormatListedTwice> {
        formats
            .into_iter()
            .try_fold(Self::default(), |mut listed, supported| {
                listed.add(supported)?;
                Ok(listed)
            })
    }

    fn add(&mut self, supported: SupportedFormat) -> Result<(), FormatListedTwice> {
        let format = supported.format;
        if self.formats.iter().any(|listed| listed.format == format) {
            Err(FormatListedTwice { format })
        } else {
            self.formats.push(supported);
            Ok(())
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[SupportedFormat] {
        &self.formats
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the format {format:?} is listed twice among the supported formats")]
pub struct FormatListedTwice {
    pub format: SurfaceFormat,
}

impl Serialize for SupportedFormats {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.formats.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SupportedFormats {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(SupportedFormatsVisitor)
    }
}

struct SupportedFormatsVisitor;

impl<'de> Visitor<'de> for SupportedFormatsVisitor {
    type Value = SupportedFormats;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a list of supported formats that names each format once")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<SupportedFormats, A::Error> {
        let mut listed = SupportedFormats::default();
        while let Some(supported) = sequence.next_element()? {
            listed.add(supported).map_err(de::Error::custom)?;
        }
        Ok(listed)
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use std::fmt;

#[cfg_attr(feature = "web-fonts", path = "web_font/decompression.rs")]
#[cfg_attr(not(feature = "web-fonts"), path = "web_font/no_decompression.rs")]
mod decompression;

pub(crate) use decompression::{decompress_to_sfnt, write_decompression_failure};

// https://www.w3.org/TR/WOFF/#WOFFHeader
// https://www.w3.org/TR/WOFF2/#woff20Header
const WOFF_SIGNATURE: &[u8] = b"wOFF";
const WOFF2_SIGNATURE: &[u8] = b"wOF2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebFontFormat {
    Woff,
    Woff2,
}

impl WebFontFormat {
    fn of(data: &[u8]) -> Option<Self> {
        match data.get(..4) {
            Some(WOFF_SIGNATURE) => Some(Self::Woff),
            Some(WOFF2_SIGNATURE) => Some(Self::Woff2),
            _ => None,
        }
    }
}

impl fmt::Display for WebFontFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Woff => "WOFF",
            Self::Woff2 => "WOFF2",
        })
    }
}

#[cfg(test)]
mod tests;

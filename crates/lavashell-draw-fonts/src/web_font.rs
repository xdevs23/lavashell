// SPDX-License-Identifier: GPL-3.0-only
use skrifa::font::Blob;
use std::fmt;
use wuff::WuffErr;

// https://www.w3.org/TR/WOFF/#WOFFHeader
// https://www.w3.org/TR/WOFF2/#woff20Header
const WOFF_SIGNATURE: &[u8] = b"wOFF";
const WOFF2_SIGNATURE: &[u8] = b"wOF2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebFontFormat {
    Woff,
    Woff2,
}

pub(crate) fn decompress_to_sfnt(data: Blob) -> Result<Blob, WebFontFormat> {
    let (format, decompressed) = match data.get(..4) {
        Some(WOFF_SIGNATURE) => (WebFontFormat::Woff, wuff::decompress_woff1(&data)),
        Some(WOFF2_SIGNATURE) => (WebFontFormat::Woff2, wuff::decompress_woff2(&data)),
        _ => return Ok(data),
    };
    decompressed
        .map(Blob::from)
        .map_err(|WuffErr::GenericError| format)
}

impl fmt::Display for WebFontFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Woff => "WOFF",
            Self::Woff2 => "WOFF2",
        })
    }
}

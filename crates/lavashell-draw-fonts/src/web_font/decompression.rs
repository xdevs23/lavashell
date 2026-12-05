// SPDX-License-Identifier: GPL-3.0-only
use super::WebFontFormat;
use skrifa::font::Blob;
use std::fmt;
use wuff::WuffErr;

pub(crate) fn decompress_to_sfnt(data: Blob) -> Result<Blob, WebFontFormat> {
    let Some(format) = WebFontFormat::of(&data) else {
        return Ok(data);
    };
    let decompressed = match format {
        WebFontFormat::Woff => wuff::decompress_woff1(&data),
        WebFontFormat::Woff2 => wuff::decompress_woff2(&data),
    };
    decompressed
        .map(Blob::from)
        .map_err(|WuffErr::GenericError| format)
}

pub(crate) fn write_decompression_failure(
    format: WebFontFormat,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    write!(f, "the {format} data does not decompress to a font")
}

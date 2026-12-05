// SPDX-License-Identifier: GPL-3.0-only
use super::{WebFontFormat, decompress_to_sfnt};
use skrifa::font::Blob;

#[test]
fn data_without_a_web_font_signature_passes_through_as_the_same_bytes() {
    for data in [b"\0\x01\0\0 sfnt".as_slice(), b"OTTO", b"wOF", b""] {
        assert_eq!(
            decompress_to_sfnt(Blob::from(data.to_vec())).as_deref(),
            Ok(data)
        );
    }
}

#[test]
fn a_web_font_that_gives_no_sfnt_fails_naming_its_format() {
    assert_eq!(
        decompress_to_sfnt(Blob::from(b"wOFFnot a font".to_vec())).err(),
        Some(WebFontFormat::Woff)
    );
    assert_eq!(
        decompress_to_sfnt(Blob::from(b"wOF2not a font".to_vec())).err(),
        Some(WebFontFormat::Woff2)
    );
}

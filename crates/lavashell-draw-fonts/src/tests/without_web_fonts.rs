// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_woff2_face_fails_as_a_web_font_that_this_build_does_not_decompress() -> Result<(), TestError> {
    let failure = FontFace::new(web_font("dm-sans-latin-wght-normal.woff2")?, 0).err();
    assert!(matches!(
        failure,
        Some(FontError::DecompressWebFont {
            format: WebFontFormat::Woff2
        })
    ));
    assert_eq!(
        failure.map(|failure| failure.to_string()).as_deref(),
        Some("this build does not include WOFF2 web font decompression")
    );
    Ok(())
}

#[test]
fn a_woff_face_fails_as_a_web_font_that_this_build_does_not_decompress() -> Result<(), TestError> {
    let sfnt = std::fs::read(&font_paths(VARIABLE_FONT)?[0])?;
    let failure = FontFace::new(woff_of(&sfnt)?, 0).err();
    assert!(matches!(
        failure,
        Some(FontError::DecompressWebFont {
            format: WebFontFormat::Woff
        })
    ));
    assert_eq!(
        failure.map(|failure| failure.to_string()).as_deref(),
        Some("this build does not include WOFF web font decompression")
    );
    assert!(FontFace::new(sfnt, 0).is_ok());
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::web_font::decompress_to_sfnt;

#[test]
fn a_woff2_face_loads_as_an_sfnt_that_has_the_weight_axis() -> Result<(), TestError> {
    let woff2 = web_font("dm-sans-latin-wght-normal.woff2")?;
    let sfnt = decompress_to_sfnt(skrifa::font::Blob::from(woff2.clone()));
    assert_eq!(
        sfnt.as_ref().map(|sfnt| sfnt.get(..4)),
        Ok(Some([0, 1, 0, 0].as_slice()))
    );
    let face = FontFace::new(woff2, 0)?;
    let fonts = FontSet::new(
        BTreeMap::from([("web".to_owned(), vec![face])]),
        SystemFonts::default(),
    );
    assert_eq!(
        instance_weight(&fonts, "web", FaceWeight::BOLD),
        Some(FaceWeight::BOLD)
    );
    Ok(())
}

#[test]
fn a_woff_face_loads_as_the_sfnt_it_wraps() -> Result<(), TestError> {
    let sfnt = std::fs::read(&font_paths(VARIABLE_FONT)?[0])?;
    let decompressed = decompress_to_sfnt(skrifa::font::Blob::from(woff_of(&sfnt)?));
    assert_eq!(
        decompressed
            .as_ref()
            .map(|decompressed| decompressed.get(..6)),
        Ok(sfnt.get(..6))
    );
    Ok(())
}

#[test]
fn a_truncated_woff2_face_does_not_decompress() -> Result<(), TestError> {
    let mut woff2 = web_font("dm-sans-latin-wght-normal.woff2")?;
    woff2.truncate(woff2.len() / 2);
    let failure = FontFace::new(woff2, 0).err();
    assert!(matches!(
        failure,
        Some(FontError::DecompressWebFont {
            format: WebFontFormat::Woff2
        })
    ));
    assert_eq!(
        failure.map(|failure| failure.to_string()).as_deref(),
        Some("the WOFF2 data does not decompress to a font")
    );
    Ok(())
}

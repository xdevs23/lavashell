// SPDX-License-Identifier: GPL-3.0-only
use crate::font_matcher::{FontMatcher, MatchRequest, MatchStyle, MatchedFont, MatchedRun};
use crate::system_family::{SystemFamily, system_family};
use lavashell_draw_fonts::{FaceFile, FamilyFaces, FontSource, GenericFamily, QueryFailure, Slope};
use std::ffi::{CStr, CString};

const SYSTEM_DEFAULT_FAMILY: GenericFamily = GenericFamily::SansSerif;
const LATIN_SAMPLE: char = 'a';
const SCRIPT_SAMPLES: [char; 6] = [
    LATIN_SAMPLE,
    '\u{3042}',
    '\u{4E00}',
    '\u{0627}',
    '\u{0410}',
    '\u{03B1}',
];

pub(crate) struct MatchedFonts<M> {
    matcher: M,
}

impl<M: FontMatcher> MatchedFonts<M> {
    pub fn new(matcher: M) -> Self {
        Self { matcher }
    }

    fn match_character(
        &self,
        family: &CStr,
        style: MatchStyle,
        locales: Option<&CStr>,
        character: char,
    ) -> MatchedRun {
        let mut units = [0; 2];
        self.matcher.match_font(&MatchRequest {
            family,
            style,
            locales,
            text: character.encode_utf16(&mut units),
        })
    }

    fn find_sample_telling_apart(&self, family: &CStr, default: &CStr) -> Option<char> {
        if family == default {
            return Some(LATIN_SAMPLE);
        }
        let font_of =
            |family, sample| (self.match_character(family, MatchStyle::NORMAL, None, sample)).font;
        (SCRIPT_SAMPLES.into_iter())
            .find(|&sample| font_of(family, sample) != font_of(default, sample))
    }

    fn faces_at_named_styles(&self, family: &CStr, sample: char) -> FamilyFaces {
        let mut distinct: Vec<MatchedFont> = Vec::new();
        for style in MatchStyle::every_named() {
            let font = self.match_character(family, style, None, sample).font;
            if !distinct.contains(&font) {
                distinct.push(font);
            }
        }
        let mut faces = FamilyFaces::default();
        for font in distinct {
            match face_file(font) {
                Ok(file) => faces.files.push(file),
                Err(unusable) => faces.unusable.push(unusable),
            }
        }
        faces
    }
}

impl<M: FontMatcher> FontSource for MatchedFonts<M> {
    fn family_faces(&self, family: &str) -> Result<Vec<FamilyFaces>, QueryFailure> {
        let SystemFamily { name, weight } = system_family(family);
        let (Ok(family), Some(default)) = (CString::new(name), system_default_family()) else {
            return Ok(Vec::new());
        };
        Ok((self.find_sample_telling_apart(&family, &default))
            .map(|sample| FamilyFaces {
                weight,
                ..self.faces_at_named_styles(&family, sample)
            })
            .into_iter()
            .collect())
    }

    fn fallback_faces(
        &self,
        character: char,
        language: Option<&str>,
    ) -> Result<Vec<FaceFile>, QueryFailure> {
        let Some(family) = system_default_family() else {
            return Ok(Vec::new());
        };
        let locales = language.and_then(|language| CString::new(language).ok());
        let run = self.match_character(&family, MatchStyle::NORMAL, locales.as_deref(), character);
        ((run.length > 0).then(|| face_file(run.font)))
            .into_iter()
            .collect()
    }
}

fn system_default_family() -> Option<CString> {
    CString::new(SYSTEM_DEFAULT_FAMILY.name()).ok()
}

fn face_file(font: MatchedFont) -> Result<FaceFile, QueryFailure> {
    let MatchedFont {
        path,
        collection_index,
        italic,
        axes,
    } = font;
    let Ok(index) = u32::try_from(collection_index) else {
        return Err(QueryFailure::FaceIndexOutOfRange {
            path,
            index: collection_index,
        });
    };
    Ok(FaceFile {
        settings: axes,
        slope: Some(if italic {
            Slope::Italic
        } else {
            Slope::Upright
        }),
        ..FaceFile::new(path, index)
    })
}

#[cfg(test)]
mod tests;

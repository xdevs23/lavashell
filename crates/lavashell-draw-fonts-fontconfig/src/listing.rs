// SPDX-License-Identifier: GPL-3.0-only
use fontconfig::{
    CharSet, FC_FAMILY, FC_FILE, FC_INDEX, FC_LANG, Fontconfig, FontconfigError, ObjectSet,
    Pattern, UnicodeCoverage, list_fonts,
};
use lavashell_draw_fonts::{
    FaceFile, FamilyBinding, FamilyFaces, FontSource, GenericFamily, QueryFailure,
};
use lavashell_draw_fonts_fontconfig_substitution::{
    SubstitutedFamily, ValueBinding, read_substituted_families,
};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};

// https://www.w3.org/TR/xml/#charsets
const LIST_END: &CStr = c"\x01\x02";
const UNBOUND_NAME: &CStr = c"\x01\x03";

pub(crate) struct FontconfigFonts;

impl FontSource for FontconfigFonts {
    fn family_faces(&self, family: &str) -> Result<Option<FamilyFaces>, QueryFailure> {
        let Ok(name) = CString::new(family) else {
            return Ok(None);
        };
        let fontconfig = Fontconfig::new().ok_or(QueryFailure::Unavailable)?;
        find_family_faces(&fontconfig, &name, family.parse::<GenericFamily>().is_ok())
            .map_err(|error| query_failure(&error))
    }

    fn fallback_faces(
        &self,
        character: char,
        language: Option<&str>,
    ) -> Result<Vec<FaceFile>, QueryFailure> {
        let fontconfig = Fontconfig::new().ok_or(QueryFailure::Unavailable)?;
        let language = language.and_then(|language| CString::new(language).ok());
        covering_faces(&fontconfig, character, language.as_deref())
            .map_err(|error| query_failure(&error))
    }
}

fn find_family_faces(
    fontconfig: &Fontconfig,
    name: &CStr,
    generic: bool,
) -> Result<Option<FamilyFaces>, FontconfigError> {
    let installed = installed_faces(fontconfig, name)?;
    if !installed.is_empty() {
        return Ok(Some(bound_faces(installed, FamilyBinding::Strong)));
    }
    let mut bound: Vec<_> = (bound_families(fontconfig, name, generic)?.into_iter())
        .map(|family| (family_binding(family.binding), family.name))
        .collect();
    bound.sort_by_key(|(binding, _)| binding.fallback_rank());
    for (binding, family) in bound {
        let faces = installed_faces(fontconfig, &family)?;
        if !faces.is_empty() {
            return Ok(Some(bound_faces(faces, binding)));
        }
    }
    Ok(None)
}

fn family_binding(binding: ValueBinding) -> FamilyBinding {
    match binding {
        ValueBinding::Strong => FamilyBinding::Strong,
        ValueBinding::Weak => FamilyBinding::Weak,
    }
}

fn bound_faces(files: Vec<FaceFile>, binding: FamilyBinding) -> FamilyFaces {
    FamilyFaces {
        files,
        binding,
        ..FamilyFaces::default()
    }
}

fn bound_families(
    fontconfig: &Fontconfig,
    name: &CStr,
    generic: bool,
) -> Result<Vec<SubstitutedFamily>, FontconfigError> {
    let bound = families_before_list_end(fontconfig, name)?;
    if generic {
        return Ok(bound);
    }
    let unbound = families_before_list_end(fontconfig, UNBOUND_NAME)?;
    Ok(bound
        .into_iter()
        .filter(|family| !unbound.iter().any(|other| other.name == family.name))
        .collect())
}

fn families_before_list_end(
    fontconfig: &Fontconfig,
    name: &CStr,
) -> Result<Vec<SubstitutedFamily>, FontconfigError> {
    let mut requested = family_pattern(fontconfig, name)?;
    requested.add_string(FC_FAMILY, LIST_END)?;
    Ok(read_substituted_families(requested)?
        .into_iter()
        .take_while(|family| family.name.as_c_str() != LIST_END)
        .filter(|family| family.name.as_c_str() != name)
        .collect())
}

fn installed_faces(
    fontconfig: &Fontconfig,
    family: &CStr,
) -> Result<Vec<FaceFile>, FontconfigError> {
    Ok(
        list_faces(fontconfig, &family_pattern(fontconfig, family)?)?
            .into_iter()
            .collect(),
    )
}

fn covering_faces(
    fontconfig: &Fontconfig,
    character: char,
    language: Option<&CStr>,
) -> Result<Vec<FaceFile>, FontconfigError> {
    let mut holding = list_faces(fontconfig, &character_pattern(fontconfig, character)?)?;
    let mut sorting = character_pattern(fontconfig, character)?;
    if let Some(language) = language {
        sorting.add_string(FC_LANG, language)?;
    }
    let mut covering = Vec::new();
    for face in sorting.sort_fonts(UnicodeCoverage::NoTrim)?.iter() {
        let face = face_file(&face)?;
        if holding.remove(&face) {
            covering.push(face);
        }
    }
    Ok(covering)
}

fn family_pattern<'f>(
    fontconfig: &'f Fontconfig,
    family: &CStr,
) -> Result<Pattern<'f>, FontconfigError> {
    let mut pattern = Pattern::new(fontconfig)?;
    pattern.add_string(FC_FAMILY, family)?;
    Ok(pattern)
}

fn character_pattern(
    fontconfig: &Fontconfig,
    character: char,
) -> Result<Pattern<'_>, FontconfigError> {
    let mut pattern = Pattern::new(fontconfig)?;
    let mut characters = CharSet::new(fontconfig)?;
    characters.add_char(character)?;
    pattern.add_charset(characters)?;
    Ok(pattern)
}

fn list_faces(
    fontconfig: &Fontconfig,
    pattern: &Pattern<'_>,
) -> Result<BTreeSet<FaceFile>, FontconfigError> {
    let mut objects = ObjectSet::new(fontconfig)?;
    objects.add(FC_FILE)?;
    objects.add(FC_INDEX)?;
    (list_fonts(pattern, Some(&objects))?.iter())
        .map(|face| face_file(&face))
        .collect()
}

fn face_file(face: &Pattern<'_>) -> Result<FaceFile, FontconfigError> {
    let (index, named_instance) = face_and_instance(face.face_index()?);
    Ok(FaceFile {
        named_instance,
        ..FaceFile::new(face.filename()?, index)
    })
}

// https://gitlab.freedesktop.org/fontconfig/fontconfig/-/blob/main/src/fcfreetype.c#L1244-1302
fn face_and_instance(index: i32) -> (u32, Option<u32>) {
    let [low, high, higher, highest] = index.to_le_bytes();
    let instance = u32::from(u16::from_le_bytes([higher, highest]));
    (
        u32::from(u16::from_le_bytes([low, high])),
        instance.checked_sub(1),
    )
}

fn query_failure(error: &FontconfigError) -> QueryFailure {
    match error {
        FontconfigError::Failed => QueryFailure::Failed,
        FontconfigError::NulError | FontconfigError::Utf8Error => QueryFailure::NotText,
        FontconfigError::NoMatch => QueryFailure::NoMatch,
        FontconfigError::TypeMismatch => QueryFailure::TypeMismatch,
        FontconfigError::NoId => QueryFailure::MissingValue,
        FontconfigError::OutOfMemory => QueryFailure::OutOfMemory,
    }
}

#[cfg(test)]
mod tests;

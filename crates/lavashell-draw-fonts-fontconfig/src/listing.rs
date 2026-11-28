// SPDX-License-Identifier: GPL-3.0-only
use fontconfig::{
    CharSet, FC_FAMILY, FC_FILE, FC_INDEX, FC_LANG, Fontconfig, FontconfigError, ObjectSet,
    Pattern, UnicodeCoverage, list_fonts,
};
use lavashell_draw_fonts::{
    BindingPlace, BindingStrength, FaceFile, FamilyBinding, FamilyFaces, FontSource, GenericFamily,
    QueryFailure,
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
    let mut bound = bound_families(fontconfig, name, generic)?;
    bound.sort_by_key(|(binding, _)| binding.fallback_rank());
    for (binding, family) in bound {
        let faces = installed_faces(fontconfig, &family)?;
        if !faces.is_empty() {
            return Ok(Some(bound_faces(faces, binding)));
        }
    }
    Ok(None)
}

fn binding_strength(binding: ValueBinding) -> BindingStrength {
    match binding {
        ValueBinding::Strong => BindingStrength::Strong,
        ValueBinding::Weak => BindingStrength::Weak,
    }
}

fn place_family(place: BindingPlace, family: SubstitutedFamily) -> (FamilyBinding, CString) {
    let strength = binding_strength(family.binding);
    (FamilyBinding { strength, place }, family.name)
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
) -> Result<Vec<(FamilyBinding, CString)>, FontconfigError> {
    let bound = substitute_in_list(fontconfig, name)?;
    let unbound = substitute_in_list(fontconfig, UNBOUND_NAME)?;
    let added_in_list = if generic { Vec::new() } else { unbound.in_list };
    let in_list = tell_entries_of_every_name(bound.in_list, added_in_list)
        .filter_map(ListEntry::bound_by_name)
        .map(|family| place_family(BindingPlace::InList, family));
    let mut after_list = tell_entries_of_every_name(bound.after_list, unbound.after_list);
    let before_every_name: Vec<_> = (after_list.by_ref())
        .map_while(ListEntry::bound_by_name)
        .collect();
    let strong_after_every_name = (after_list.filter_map(ListEntry::bound_by_name))
        .filter(|family| family.binding == ValueBinding::Strong);
    let after_list = (before_every_name.into_iter())
        .chain(strong_after_every_name)
        .map(|family| place_family(BindingPlace::AfterList, family));
    Ok(in_list.chain(after_list).collect())
}

enum ListEntry {
    BoundByName(SubstitutedFamily),
    AddedToEveryName,
}

impl ListEntry {
    fn bound_by_name(self) -> Option<SubstitutedFamily> {
        match self {
            Self::BoundByName(family) => Some(family),
            Self::AddedToEveryName => None,
        }
    }
}

fn tell_entries_of_every_name(
    families: Vec<SubstitutedFamily>,
    mut added_to_every_name: Vec<SubstitutedFamily>,
) -> impl Iterator<Item = ListEntry> {
    families.into_iter().map(move |family| {
        match added_to_every_name
            .iter()
            .position(|added| *added == family)
        {
            Some(added) => {
                let _each_added_entry_matches_once = added_to_every_name.swap_remove(added);
                ListEntry::AddedToEveryName
            }
            None => ListEntry::BoundByName(family),
        }
    })
}

struct SubstitutedList {
    in_list: Vec<SubstitutedFamily>,
    after_list: Vec<SubstitutedFamily>,
}

fn substitute_in_list(
    fontconfig: &Fontconfig,
    name: &CStr,
) -> Result<SubstitutedList, FontconfigError> {
    let mut requested = family_pattern(fontconfig, name)?;
    requested.add_string(FC_FAMILY, LIST_END)?;
    let mut families = read_substituted_families(requested)?.into_iter();
    Ok(SubstitutedList {
        in_list: (families.by_ref())
            .take_while(|family| family.name.as_c_str() != LIST_END)
            .collect(),
        after_list: families.collect(),
    })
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

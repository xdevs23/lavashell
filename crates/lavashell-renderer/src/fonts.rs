// SPDX-License-Identifier: GPL-3.0-only
mod skia_faces;

use crate::Error;
use crate::failure::{DrawFailure, Failures};
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{
    AxisSetting, FaceStyle, FaceWeight, FontFace, FontInstance, FontSet, Slope, SystemFonts,
};
use num_traits::AsPrimitive;
use skia_faces::SkiaFaces;
use skia_safe::FontMgr;
use skia_safe::font_style::{Slant, Weight as SkiaWeight};
use skia_safe::textlayout::FontCollection;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use skia_faces::with_location_arguments;

#[derive(Clone, Debug)]
pub enum FontOrigin {
    Embedded,
    File(PathBuf),
}

impl fmt::Display for FontOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Embedded => f.write_str("embedded font"),
            Self::File(path) => write!(f, "font file {}", path.display()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RegisteredFont {
    pub alias: String,
    pub origin: FontOrigin,
}

impl fmt::Display for RegisteredFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} registered as {}", self.origin, self.alias)
    }
}

#[derive(Clone, Debug)]
struct Face {
    bytes: Arc<[u8]>,
    origin: FontOrigin,
}

#[derive(Clone, Debug)]
enum Source {
    Embedded(Vec<Face>),
    System(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Fonts {
    registered: BTreeMap<String, Source>,
    sources: SystemFonts,
}

impl Fonts {
    #[must_use]
    pub fn new(sources: SystemFonts) -> Self {
        Self {
            registered: BTreeMap::new(),
            sources,
        }
    }

    pub fn embedded(
        self,
        alias: impl Into<String>,
        bytes: impl Into<Arc<[u8]>>,
    ) -> Result<Self, Error> {
        let face = Face {
            bytes: bytes.into(),
            origin: FontOrigin::Embedded,
        };
        self.registered(alias.into(), Source::Embedded(vec![face]))
    }

    pub fn file(self, alias: impl Into<String>, path: impl AsRef<Path>) -> Result<Self, Error> {
        self.files(alias, [path])
    }

    pub fn files(
        self,
        alias: impl Into<String>,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> Result<Self, Error> {
        let alias = alias.into();
        let faces: Vec<_> = (paths.into_iter())
            .map(|path| read_font_file(path.as_ref()))
            .collect::<Result<_, _>>()?;
        if faces.is_empty() {
            return Err(Error::NoFontFiles { alias });
        }
        self.registered(alias, Source::Embedded(faces))
    }

    pub fn system(
        self,
        alias: impl Into<String>,
        families: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, Error> {
        let families = families.into_iter().map(Into::into).collect();
        self.registered(alias.into(), Source::System(families))
    }

    fn registered(mut self, alias: String, source: Source) -> Result<Self, Error> {
        if self.registered.contains_key(&alias) {
            return Err(Error::DuplicateFontAlias(alias));
        }
        self.registered.extend([(alias, source)]);
        Ok(self)
    }

    pub(crate) fn load(&self, failures: Failures) -> Result<LoadedFonts, Error> {
        let skia = SkiaFaces::new(FontMgr::custom_empty().ok_or(Error::NoFontDecoder)?);
        let mut families = BTreeMap::new();
        for (alias, source) in &self.registered {
            let Source::Embedded(faces) = source else {
                continue;
            };
            let faces = (faces.iter())
                .map(|Face { bytes, origin }| {
                    let font = || RegisteredFont {
                        alias: alias.clone(),
                        origin: origin.clone(),
                    };
                    let face = FontFace::new(Arc::clone(bytes), 0).map_err(|source| {
                        Error::ReadFontFace {
                            font: font(),
                            source: Box::new(source),
                        }
                    })?;
                    if skia.decodes(&face) {
                        Ok(face)
                    } else {
                        Err(Error::RenderFontFace { font: font() })
                    }
                })
                .collect::<Result<_, _>>()?;
            let _no_family_was_registered_under_the_alias = families.insert(alias.clone(), faces);
        }
        let aliases = (self.registered.iter())
            .filter_map(|(alias, source)| match source {
                Source::System(families) if !families.is_empty() => {
                    Some((alias.clone(), families.clone()))
                }
                _ => None,
            })
            .collect();
        Ok(LoadedFonts {
            aliases,
            set: FontSet::new(families, self.sources.clone()),
            skia,
            failures,
        })
    }
}

pub(crate) struct LoadedFonts {
    aliases: BTreeMap<String, Vec<String>>,
    set: FontSet,
    skia: SkiaFaces,
    failures: Failures,
}

pub(crate) struct ChosenFaces {
    pub families: Vec<String>,
    pub location: Vec<AxisSetting>,
}

impl LoadedFonts {
    pub fn chosen_faces(
        &mut self,
        alias: &str,
        text: &str,
        weight: FontWeight,
        slant: Slant,
    ) -> ChosenFaces {
        let families = alias_families(&self.aliases, alias);
        let whole: f32 = (*skia_weight(weight)).as_();
        let style = FaceStyle {
            weight: FaceWeight::new(whole),
            slope: slope_of(slant),
        };
        let fallback = self.set.fallback(&families, style);
        self.record(&fallback.failures);
        let mut instances = fallback.found;
        for character in text.chars().filter(|character| !character.is_control()) {
            if instances.iter().any(|instance| instance.maps(character)) {
                continue;
            }
            let covering = self.set.face_for(character, &families, style);
            self.record(&covering.failures);
            instances.extend(covering.found);
        }
        if instances.is_empty() {
            self.failures.record(DrawFailure::NoFamily);
        }
        let location = (instances.first())
            .map(|instance| instance.location().to_vec())
            .unwrap_or_default();
        let families = (instances.iter())
            .filter_map(|instance| self.registered_family(instance))
            .collect();
        ChosenFaces { families, location }
    }

    pub fn static_face_weights(&self, alias: &str) -> Vec<FontWeight> {
        for name in alias_families(&self.aliases, alias) {
            let family = self.set.family(name);
            self.record(&family.failures);
            if let Some(family) = family.found {
                return (family.fixed_weights(Slope::Upright).into_iter())
                    .filter_map(|weight| FontWeight::saturating(f64::from(weight.value())).ok())
                    .collect();
            }
        }
        Vec::new()
    }

    pub fn collection(&self) -> FontCollection {
        let mut collection = FontCollection::new();
        collection.set_asset_font_manager(Some(self.skia.manager()));
        collection
    }

    pub fn uncached_collection(&self) -> FontCollection {
        let mut collection = self.collection();
        collection.paragraph_cache_mut().turn_on(false);
        collection
    }

    fn registered_family(&mut self, instance: &FontInstance) -> Option<String> {
        let family = self.skia.family_of(instance);
        if family.is_none() {
            self.failures.record(DrawFailure::RenderFontFace);
        }
        family
    }

    fn record(&self, failures: &[lavashell_draw_fonts::FontSourceError]) {
        for failure in failures {
            self.failures
                .record_caused(DrawFailure::SystemFonts, failure);
        }
    }
}

fn read_font_file(path: &Path) -> Result<Face, Error> {
    std::fs::read(path)
        .map(|bytes| Face {
            bytes: Arc::from(bytes),
            origin: FontOrigin::File(path.to_owned()),
        })
        .map_err(|source| Error::ReadFont {
            path: path.to_owned(),
            source,
        })
}

fn alias_families<'a>(aliases: &'a BTreeMap<String, Vec<String>>, alias: &'a str) -> Vec<&'a str> {
    (aliases.get(alias)).map_or_else(
        || vec![alias],
        |families| families.iter().map(String::as_str).collect(),
    )
}

fn slope_of(slant: Slant) -> Slope {
    match slant {
        Slant::Upright => Slope::Upright,
        Slant::Italic => Slope::Italic,
        Slant::Oblique => Slope::Oblique,
    }
}

pub(crate) fn skia_weight(weight: FontWeight) -> SkiaWeight {
    let whole: i32 = weight.get().round().as_();
    SkiaWeight::from(whole)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_font::{PROBE_FAMILY, no_system_fonts};

    #[test]
    fn invalid_font_data_fails_to_load() -> Result<(), Error> {
        assert!(matches!(
            no_system_fonts()
                .embedded("broken", b"invalid font".as_slice())?
                .load(Failures::default()),
            Err(Error::ReadFontFace { .. })
        ));
        Ok(())
    }

    #[test]
    fn a_second_registration_of_an_alias_fails() -> Result<(), Error> {
        let fonts = no_system_fonts().system("mono", ["Iosevka"])?;
        assert!(matches!(
            fonts.system("mono", ["monospace"]),
            Err(Error::DuplicateFontAlias(alias)) if alias == "mono"
        ));
        Ok(())
    }

    #[test]
    fn an_alias_without_font_files_fails() {
        assert!(matches!(
            no_system_fonts().files(PROBE_FAMILY, Vec::<&Path>::new()),
            Err(Error::NoFontFiles { alias }) if alias == PROBE_FAMILY
        ));
    }

    #[test]
    fn a_text_file_fails_to_decode_with_its_path() -> Result<(), Error> {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(matches!(
            no_system_fonts().file(PROBE_FAMILY, &manifest)?.load(Failures::default()),
            Err(Error::ReadFontFace { font: RegisteredFont { origin: FontOrigin::File(path), .. }, .. })
                if path == manifest
        ));
        Ok(())
    }

    #[test]
    fn a_system_alias_lists_its_families_in_order() -> Result<(), Error> {
        let fonts = no_system_fonts().system("mono", ["Iosevka", "monospace"])?;
        let loaded = fonts.load(Failures::default())?;
        assert_eq!(
            alias_families(&loaded.aliases, "mono"),
            ["Iosevka", "monospace"]
        );
        assert_eq!(alias_families(&loaded.aliases, "app"), ["app"]);
        Ok(())
    }
}

#[cfg(test)]
mod variable_font_tests {
    use crate::failure::Failures;
    use crate::test_error::TestError;
    use crate::test_font::PROBE_FAMILY;
    use lavashell_core::scene::FontWeight;
    use lavashell_draw_fonts::{AxisSetting, AxisTag};
    use skia_safe::font_style::Slant;

    #[test]
    fn variable_weights_share_one_registered_face_at_distinct_locations() -> Result<(), TestError> {
        let mut fonts = crate::test_font::test_font()?.load(Failures::default())?;
        let mut families = std::collections::BTreeSet::new();
        for weight in [500, 550, 700] {
            let chosen = fonts.chosen_faces(
                PROBE_FAMILY,
                "Weight",
                FontWeight::saturating_whole(weight),
                Slant::Upright,
            );
            let weight_setting = AxisSetting {
                axis: AxisTag::WEIGHT,
                value: f32::from(u16::try_from(weight)?),
            };
            assert!(chosen.location.contains(&weight_setting));
            families.extend(chosen.families);
        }
        assert_eq!(families.len(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod static_face_tests {
    use crate::failure::Failures;
    use crate::test_error::TestError;
    use crate::test_font::PROBE_FAMILY;
    use lavashell_core::scene::FontWeight;
    use skia_safe::FontStyle;
    use skia_safe::font_style::{Slant, Weight, Width};

    #[test]
    fn static_faces_registered_under_one_alias_match_the_closest_weight() -> Result<(), TestError> {
        let mut fonts = crate::test_font::static_test_faces()?.load(Failures::default())?;
        let mut collection = fonts.collection();
        let mut identities = std::collections::BTreeSet::new();
        for (wanted, matched) in [
            (400, Weight::NORMAL),
            (600, Weight::BOLD),
            (700, Weight::BOLD),
        ] {
            let chosen = fonts.chosen_faces(
                PROBE_FAMILY,
                "Weight",
                FontWeight::saturating_whole(wanted),
                Slant::Upright,
            );
            assert_eq!(chosen.location, []);
            let style = FontStyle::new(matched, Width::NORMAL, Slant::Upright);
            let faces = collection.find_typefaces(&chosen.families, style);
            assert_eq!(faces.len(), 1);
            assert_eq!(faces[0].font_style().weight(), matched);
            let _repeated_weights_share_their_face = identities.insert(faces[0].unique_id());
        }
        assert_eq!(identities.len(), 2);
        Ok(())
    }
}

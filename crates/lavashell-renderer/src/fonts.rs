// SPDX-License-Identifier: GPL-3.0-only
use crate::failure::{DrawFailure, Failures};
use crate::{Error, FontRegistrationError};
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{FaceWeight, FontFace, FontSet, FontSourceError, Slope, SystemFonts};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

#[must_use]
pub fn create_unregistered_fonts(system: SystemFonts) -> Fonts {
    Fonts {
        registered: BTreeMap::new(),
        sources: system,
    }
}

impl Fonts {
    pub fn embedded(
        self,
        alias: impl Into<String>,
        bytes: impl Into<Arc<[u8]>>,
    ) -> Result<Self, FontRegistrationError> {
        let face = Face {
            bytes: bytes.into(),
            origin: FontOrigin::Embedded,
        };
        self.registered(alias.into(), Source::Embedded(vec![face]))
    }

    pub fn file(
        self,
        alias: impl Into<String>,
        path: impl AsRef<Path>,
    ) -> Result<Self, FontRegistrationError> {
        self.files(alias, [path])
    }

    pub fn files(
        self,
        alias: impl Into<String>,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> Result<Self, FontRegistrationError> {
        let alias = alias.into();
        let faces: Vec<_> = (paths.into_iter())
            .map(|path| read_font_file(path.as_ref()))
            .collect::<Result<_, _>>()?;
        if faces.is_empty() {
            return Err(FontRegistrationError::NoFontFiles { alias });
        }
        self.registered(alias, Source::Embedded(faces))
    }

    pub fn system(
        self,
        alias: impl Into<String>,
        families: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, FontRegistrationError> {
        let families = families.into_iter().map(Into::into).collect();
        self.registered(alias.into(), Source::System(families))
    }

    fn registered(mut self, alias: String, source: Source) -> Result<Self, FontRegistrationError> {
        if self.registered.contains_key(&alias) {
            return Err(FontRegistrationError::DuplicateFontAlias(alias));
        }
        self.registered.extend([(alias, source)]);
        Ok(self)
    }

    pub(crate) fn load(&self, failures: Failures) -> Result<LoadedFonts, Error> {
        let mut families = BTreeMap::new();
        for (alias, source) in &self.registered {
            let Source::Embedded(faces) = source else {
                continue;
            };
            let faces = (faces.iter())
                .map(|Face { bytes, origin }| {
                    FontFace::new(Arc::clone(bytes), 0).map_err(|source| Error::ReadFontFace {
                        font: RegisteredFont {
                            alias: alias.clone(),
                            origin: origin.clone(),
                        },
                        source: Box::new(source),
                    })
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
            failures,
        })
    }
}

pub(crate) struct LoadedFonts {
    aliases: BTreeMap<String, Vec<String>>,
    set: FontSet,
    failures: Failures,
}

impl LoadedFonts {
    pub fn set(&self) -> &FontSet {
        &self.set
    }

    pub fn families(&self, alias: &str) -> Vec<String> {
        (alias_families(&self.aliases, alias).into_iter())
            .map(str::to_owned)
            .collect()
    }

    pub fn face_weights(&self, alias: &str) -> Vec<RangeInclusive<FontWeight>> {
        for name in alias_families(&self.aliases, alias) {
            let family = self.set.family(name);
            self.record(&family.failures);
            if let Some(family) = family.found {
                return (family.face_weights(Slope::Upright).into_iter())
                    .filter_map(font_weights)
                    .collect();
            }
        }
        Vec::new()
    }

    pub fn record(&self, failures: &[FontSourceError]) {
        for failure in failures {
            self.failures
                .record_caused(DrawFailure::SystemFonts, failure);
        }
    }
}

fn read_font_file(path: &Path) -> Result<Face, FontRegistrationError> {
    std::fs::read(path)
        .map(|bytes| Face {
            bytes: Arc::from(bytes),
            origin: FontOrigin::File(path.to_owned()),
        })
        .map_err(|source| FontRegistrationError::ReadFont {
            path: path.to_owned(),
            source,
        })
}

fn font_weights(weights: RangeInclusive<FaceWeight>) -> Option<RangeInclusive<FontWeight>> {
    let font_weight = |weight: &FaceWeight| FontWeight::saturating(f64::from(weight.value())).ok();
    Some(font_weight(weights.start())?..=font_weight(weights.end())?)
}

fn alias_families<'a>(aliases: &'a BTreeMap<String, Vec<String>>, alias: &'a str) -> Vec<&'a str> {
    (aliases.get(alias)).map_or_else(
        || vec![alias],
        |families| families.iter().map(String::as_str).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;
    use crate::test_font::{PROBE_FAMILY, no_system_fonts};

    #[test]
    fn invalid_font_data_fails_to_load() -> Result<(), TestError> {
        assert!(matches!(
            no_system_fonts()
                .embedded("broken", b"invalid font".as_slice())?
                .load(Failures::default()),
            Err(Error::ReadFontFace { .. })
        ));
        Ok(())
    }

    #[test]
    fn a_second_registration_of_an_alias_fails() -> Result<(), TestError> {
        let fonts = no_system_fonts().system("mono", ["Iosevka"])?;
        assert!(matches!(
            fonts.system("mono", ["monospace"]),
            Err(FontRegistrationError::DuplicateFontAlias(alias)) if alias == "mono"
        ));
        Ok(())
    }

    #[test]
    fn an_alias_without_font_files_fails() {
        assert!(matches!(
            no_system_fonts().files(PROBE_FAMILY, Vec::<&Path>::new()),
            Err(FontRegistrationError::NoFontFiles { alias }) if alias == PROBE_FAMILY
        ));
    }

    #[test]
    fn a_text_file_fails_to_decode_with_its_path() -> Result<(), TestError> {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(matches!(
            no_system_fonts().file(PROBE_FAMILY, &manifest)?.load(Failures::default()),
            Err(Error::ReadFontFace { font: RegisteredFont { origin: FontOrigin::File(path), .. }, .. })
                if path == manifest
        ));
        Ok(())
    }

    #[test]
    fn a_system_alias_lists_its_families_in_order() -> Result<(), TestError> {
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

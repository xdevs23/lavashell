// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{FontSourceError, QueryFailure};
use crate::face::{FaceFile, FaceId, FontFace, FontInstance};
use crate::family::{AcceptedFace, FontFamily};
use crate::generic::GenericFamily;
use crate::matching::FaceStyle;
use crate::source::{FamilyBinding, FamilyFaces, SystemFonts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

const DEFAULT_FAMILY: GenericFamily = GenericFamily::SansSerif;

pub struct FontSet {
    registered: BTreeMap<String, Arc<FontFamily>>,
    sources: SystemFonts,
    lookups: Mutex<Lookups>,
}

#[derive(Debug)]
pub struct Lookup<T> {
    pub found: T,
    pub failures: Vec<FontSourceError>,
}

#[derive(Default)]
struct Lookups {
    loaded_system_families: BTreeMap<String, Vec<Arc<FontFamily>>>,
    faces_by_character: BTreeMap<char, Option<AcceptedFace>>,
    face_ids: BTreeMap<FaceFile, FaceId>,
    next_face: u32,
}

impl FontSet {
    #[must_use]
    pub fn new(registered: BTreeMap<String, Vec<FontFace>>, sources: SystemFonts) -> Self {
        let mut ids = (0..).map(FaceId);
        let registered = (registered.into_iter())
            .map(|(name, faces)| {
                let faces = (faces.into_iter())
                    .zip(&mut ids)
                    .map(|(face, id)| AcceptedFace { id, face })
                    .collect();
                (
                    name,
                    Arc::new(FontFamily::new(faces, None, FamilyBinding::default())),
                )
            })
            .collect();
        let next_face = ids.next().map_or(0, |FaceId(next)| next);
        Self {
            registered,
            sources,
            lookups: Mutex::new(Lookups {
                next_face,
                ..Lookups::default()
            }),
        }
    }

    pub fn family(&self, name: &str) -> Lookup<Option<Arc<FontFamily>>> {
        let Lookup { found, failures } = self.families(name);
        Lookup {
            found: found.into_iter().next(),
            failures,
        }
    }

    pub fn families(&self, name: &str) -> Lookup<Vec<Arc<FontFamily>>> {
        if let Some(family) = self.registered.get(name) {
            return Lookup::found(vec![Arc::clone(family)]);
        }
        if let Some(loaded) =
            self.with_lookups(|lookups| lookups.loaded_system_families.get(name).cloned())
        {
            return Lookup::found(loaded);
        }
        let Lookup { found, failures } = self.find_system_families(name);
        let found = self.with_lookups(|lookups| {
            (lookups.loaded_system_families.entry(name.to_owned()))
                .or_insert(found)
                .clone()
        });
        Lookup { found, failures }
    }

    pub fn fallback(&self, families: &[&str], style: FaceStyle) -> Lookup<Vec<FontInstance>> {
        let Lookup { found, failures } = self.fallback_families(families);
        let found = (found.iter())
            .filter_map(|family| family.instance(style))
            .collect();
        Lookup { found, failures }
    }

    fn fallback_families(&self, families: &[&str]) -> Lookup<Vec<Arc<FontFamily>>> {
        let mut failures = Vec::new();
        let mut families_of = |name| {
            let Lookup {
                found,
                failures: failed,
            } = self.families(name);
            failures.extend(failed);
            found
        };
        let mut requested: Vec<_> = (requested_once(families).into_iter())
            .flat_map(&mut families_of)
            .collect();
        requested.sort_by_key(|family| family.binding().fallback_rank());
        let appended_default = if families.contains(&DEFAULT_FAMILY.name()) {
            Vec::new()
        } else {
            families_of(DEFAULT_FAMILY.name())
        };
        let mut listed = BTreeSet::new();
        let found = (requested.into_iter().chain(appended_default))
            .filter(|family| listed.insert(family.face_ids()))
            .collect();
        Lookup { found, failures }
    }

    pub fn face_for(
        &self,
        character: char,
        families: &[&str],
        style: FaceStyle,
    ) -> Lookup<Option<FontInstance>> {
        let Lookup {
            found,
            mut failures,
        } = self.fallback(families, style);
        if let Some(listed) = found.into_iter().find(|instance| instance.maps(character)) {
            return Lookup {
                found: Some(listed),
                failures,
            };
        }
        let covering = self.face_covering(character);
        failures.extend(covering.failures);
        Lookup {
            found: covering.found.map(|accepted| accepted.instance(style)),
            failures,
        }
    }

    fn find_system_families(&self, name: &str) -> Lookup<Vec<Arc<FontFamily>>> {
        let mut failures = Vec::new();
        for source in self.sources.sources() {
            match source.family_faces(name) {
                Ok(listed) => {
                    let families: Vec<_> = (listed.into_iter())
                        .filter_map(|listed| self.accept_family(name, listed, &mut failures))
                        .collect();
                    if !families.is_empty() {
                        return Lookup {
                            found: families,
                            failures,
                        };
                    }
                }
                Err(cause) => failures.push(unlisted(name, cause)),
            }
        }
        Lookup {
            found: Vec::new(),
            failures,
        }
    }

    fn accept_family(
        &self,
        name: &str,
        listed: FamilyFaces,
        failures: &mut Vec<FontSourceError>,
    ) -> Option<Arc<FontFamily>> {
        failures.extend((listed.unusable.into_iter()).map(|cause| unlisted(name, cause)));
        let mut accepted = Vec::new();
        for read in listed.files.iter().filter_map(|file| self.accept(file)) {
            match read {
                Ok(face) => accepted.push(face),
                Err(failure) => failures.push(failure),
            }
        }
        (!accepted.is_empty())
            .then(|| Arc::new(FontFamily::new(accepted, listed.weight, listed.binding)))
    }

    fn face_covering(&self, character: char) -> Lookup<Option<AcceptedFace>> {
        if let Some(cached) =
            self.with_lookups(|lookups| lookups.faces_by_character.get(&character).cloned())
        {
            return Lookup::found(cached);
        }
        let mut failures = Vec::new();
        let mut covering = None;
        for source in self.sources.sources() {
            match source.fallback_faces(character, None) {
                Ok(files) => {
                    for read in files.iter().filter_map(|file| self.accept(file)) {
                        match read {
                            Ok(face) if face.face.maps(character) => {
                                covering = Some(face);
                                break;
                            }
                            Ok(_) => {}
                            Err(failure) => failures.push(failure),
                        }
                    }
                }
                Err(cause) => {
                    failures.push(FontSourceError::ListFallbackFaces { character, cause });
                }
            }
            if covering.is_some() {
                break;
            }
        }
        let found = self.with_lookups(|lookups| {
            (lookups.faces_by_character.entry(character))
                .or_insert(covering)
                .clone()
        });
        Lookup { found, failures }
    }

    fn accept(&self, file: &FaceFile) -> Option<Result<AcceptedFace, FontSourceError>> {
        let face = match self.sources.face(file) {
            Ok(face) => face?,
            Err(source) => return Some(Err(FontSourceError::ReadSystemFace { source })),
        };
        let id = self.with_lookups(|lookups| {
            let Lookups {
                face_ids,
                next_face,
                ..
            } = lookups;
            *face_ids.entry(file.clone()).or_insert_with(|| {
                let id = FaceId(*next_face);
                *next_face += 1;
                id
            })
        });
        Some(Ok(AcceptedFace { id, face }))
    }

    fn with_lookups<R>(&self, look_up: impl FnOnce(&mut Lookups) -> R) -> R {
        look_up(&mut self.lookups.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<T> Lookup<T> {
    fn found(found: T) -> Self {
        Self {
            found,
            failures: Vec::new(),
        }
    }
}

fn unlisted(name: &str, cause: QueryFailure) -> FontSourceError {
    FontSourceError::ListFamilyFaces {
        family: name.to_owned(),
        cause,
    }
}

fn requested_once<'n>(families: &[&'n str]) -> Vec<&'n str> {
    let mut named = BTreeSet::new();
    (families.iter().copied())
        .filter(|name| named.insert(*name))
        .collect()
}

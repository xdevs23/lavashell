// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{FontSourceError, QueryFailure};
use crate::face::{FaceFile, FaceId, FontFace, FontInstance};
use crate::family::{AcceptedFace, FontFamily};
use crate::generic::GenericFamily;
use crate::matching::FaceStyle;
use crate::source::{FamilyBinding, FamilyFaces, SystemFonts};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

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

#[derive(Clone)]
pub(crate) enum ChainedFamily {
    Registered(Arc<FontFamily>),
    Listed(Arc<ListedFamily>),
}

pub(crate) struct ListedFamily {
    name: String,
    faces: FamilyFaces,
    loaded: OnceLock<Option<Arc<FontFamily>>>,
}

#[derive(Default)]
struct Lookups {
    listed_families: BTreeMap<String, Vec<Arc<ListedFamily>>>,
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
        let Lookup {
            found,
            mut failures,
        } = self.chained_families(name);
        let found = (found.iter()).find_map(|chained| self.load(chained, &mut failures));
        Lookup { found, failures }
    }

    pub fn fallback(&self, families: &[&str], style: FaceStyle) -> Lookup<Vec<FontInstance>> {
        let Lookup {
            found,
            mut failures,
        } = self.fallback_chain(families);
        let found = (found.iter())
            .find_map(|chained| self.load(chained, &mut failures)?.instance(style))
            .into_iter()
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
        } = self.fallback_chain(families);
        let listed = (found.iter()).find_map(|chained| {
            (self.load(chained, &mut failures)?.instance(style))
                .filter(|instance| instance.maps(character))
        });
        if listed.is_some() {
            return Lookup {
                found: listed,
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

    pub(crate) fn fallback_chain(&self, families: &[&str]) -> Lookup<Vec<ChainedFamily>> {
        let mut failures = Vec::new();
        let mut families_of = |name| {
            let Lookup {
                found,
                failures: failed,
            } = self.chained_families(name);
            failures.extend(failed);
            found
        };
        let mut requested: Vec<_> = (requested_once(families).into_iter())
            .flat_map(&mut families_of)
            .collect();
        requested.sort_by_key(|chained| chained.binding().fallback_rank());
        let appended_default = if families.contains(&DEFAULT_FAMILY.name()) {
            Vec::new()
        } else {
            families_of(DEFAULT_FAMILY.name())
        };
        let mut listed = BTreeSet::new();
        let found = (requested.into_iter().chain(appended_default))
            .filter(|chained| match chained {
                ChainedFamily::Registered(_) => true,
                ChainedFamily::Listed(listed_family) => {
                    listed.insert(listed_family.faces.files.clone())
                }
            })
            .collect();
        Lookup { found, failures }
    }

    fn chained_families(&self, name: &str) -> Lookup<Vec<ChainedFamily>> {
        if let Some(family) = self.registered.get(name) {
            return Lookup::found(vec![ChainedFamily::Registered(Arc::clone(family))]);
        }
        let chained = |listed: Vec<Arc<ListedFamily>>| {
            listed.into_iter().map(ChainedFamily::Listed).collect()
        };
        if let Some(listed) =
            self.with_lookups(|lookups| lookups.listed_families.get(name).cloned())
        {
            return Lookup::found(chained(listed));
        }
        let Lookup { found, failures } = self.list_system_families(name);
        let found = self.with_lookups(|lookups| {
            (lookups.listed_families.entry(name.to_owned()))
                .or_insert(found)
                .clone()
        });
        Lookup {
            found: chained(found),
            failures,
        }
    }

    fn list_system_families(&self, name: &str) -> Lookup<Vec<Arc<ListedFamily>>> {
        let mut failures = Vec::new();
        for source in self.sources.sources() {
            match source.family_faces(name) {
                Ok(listed) if !listed.is_empty() => {
                    let found = (listed.into_iter())
                        .map(|faces| {
                            Arc::new(ListedFamily {
                                name: name.to_owned(),
                                faces,
                                loaded: OnceLock::new(),
                            })
                        })
                        .collect();
                    return Lookup { found, failures };
                }
                Ok(_) => {}
                Err(cause) => failures.push(unlisted(name, cause)),
            }
        }
        Lookup {
            found: Vec::new(),
            failures,
        }
    }

    fn load(
        &self,
        chained: &ChainedFamily,
        failures: &mut Vec<FontSourceError>,
    ) -> Option<Arc<FontFamily>> {
        match chained {
            ChainedFamily::Registered(family) => Some(Arc::clone(family)),
            ChainedFamily::Listed(listed) => (listed.loaded)
                .get_or_init(|| self.accept_family(listed, failures))
                .clone(),
        }
    }

    fn accept_family(
        &self,
        listed: &ListedFamily,
        failures: &mut Vec<FontSourceError>,
    ) -> Option<Arc<FontFamily>> {
        let ListedFamily { name, faces, .. } = listed;
        failures.extend((faces.unusable.iter().cloned()).map(|cause| unlisted(name, cause)));
        let mut accepted = Vec::new();
        for read in faces.files.iter().filter_map(|file| self.accept(file)) {
            match read {
                Ok(face) => accepted.push(face),
                Err(failure) => failures.push(failure),
            }
        }
        (!accepted.is_empty())
            .then(|| Arc::new(FontFamily::new(accepted, faces.weight, faces.binding)))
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

impl ChainedFamily {
    pub(crate) fn binding(&self) -> FamilyBinding {
        match self {
            Self::Registered(family) => family.binding(),
            Self::Listed(listed) => listed.faces.binding,
        }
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

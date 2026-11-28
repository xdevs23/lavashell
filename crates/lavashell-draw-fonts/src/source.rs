// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{FontError, QueryFailure};
use crate::face::{FaceFile, FontFace};
use crate::matching::FaceWeight;
use lavashell_store::Store;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

pub trait FontSource: Send + Sync {
    fn family_faces(&self, family: &str) -> Result<Option<FamilyFaces>, QueryFailure>;

    fn fallback_faces(
        &self,
        character: char,
        language: Option<&str>,
    ) -> Result<Vec<FaceFile>, QueryFailure>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FamilyBinding {
    pub strength: BindingStrength,
    pub place: BindingPlace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindingStrength {
    #[default]
    Strong,
    Weak,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindingPlace {
    BeforeEveryList,
    #[default]
    InList,
    AfterList,
    AtEndOfEveryList,
}

impl FamilyBinding {
    #[must_use]
    pub const fn fallback_rank(self) -> (u8, u8) {
        (self.strength.fallback_rank(), self.place.fallback_rank())
    }
}

impl BindingStrength {
    const fn fallback_rank(self) -> u8 {
        match self {
            Self::Strong => 0,
            Self::Weak => 1,
        }
    }
}

impl BindingPlace {
    const fn fallback_rank(self) -> u8 {
        match self {
            Self::BeforeEveryList => 0,
            Self::InList => 1,
            Self::AfterList => 2,
            Self::AtEndOfEveryList => 3,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FamilyFaces {
    pub files: Vec<FaceFile>,
    pub weight: Option<FaceWeight>,
    pub binding: FamilyBinding,
    pub unusable: Vec<QueryFailure>,
}

#[derive(Clone, Default)]
pub struct SystemFonts {
    sources: Vec<Arc<dyn FontSource>>,
    faces: Arc<Mutex<BTreeMap<FaceFile, Option<FontFace>>>>,
}

pub fn add_source(store: &mut Store, source: Arc<dyn FontSource>) {
    store.layer(|system_fonts: &mut SystemFonts| system_fonts.sources.push(source));
}

impl SystemFonts {
    #[must_use]
    pub fn registered_in(store: &Store) -> Self {
        store.get::<Self>().cloned().unwrap_or_default()
    }

    pub(crate) fn sources(&self) -> &[Arc<dyn FontSource>] {
        &self.sources
    }

    pub(crate) fn face(&self, file: &FaceFile) -> Result<Option<FontFace>, FontError> {
        if let Some(read) = self.with_faces(|faces| faces.get(file).cloned()) {
            return Ok(read);
        }
        let read = FontFace::read(file);
        let face = read.as_ref().ok().cloned();
        self.with_faces(|faces| {
            let _the_first_read_wins = faces.entry(file.clone()).or_insert(face);
        });
        read.map(Some)
    }

    fn with_faces<R>(
        &self,
        use_faces: impl FnOnce(&mut BTreeMap<FaceFile, Option<FontFace>>) -> R,
    ) -> R {
        use_faces(&mut self.faces.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl fmt::Debug for SystemFonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (f.debug_struct("SystemFonts"))
            .field("sources", &self.sources.len())
            .finish_non_exhaustive()
    }
}

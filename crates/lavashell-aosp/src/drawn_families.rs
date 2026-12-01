// SPDX-License-Identifier: GPL-3.0-only
use crate::theme_fonts::{DrawnFamily, ThemedFamilies, ThemedFamily};
use lavashell_actor::lock_ignoring_poison;
use lavashell_core::platform::{FontRoles, RoleFont};
use lavashell_draw_fonts::{FaceFile, FamilyFaces, FontSource, QueryFailure};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct DrawnFamilies {
    named: Mutex<Vec<(String, DrawnFamily)>>,
}

impl DrawnFamilies {
    pub(crate) fn font_roles(&self, themed: &ThemedFamilies) -> FontRoles {
        FontRoles::from_fn(|role| {
            let standard = role.standard_font();
            let Some(font) = themed.font(role) else {
                return standard;
            };
            let family = match &font.family {
                ThemedFamily::Named(name) => name.clone(),
                ThemedFamily::Drawn(drawn) => self.name_of(drawn),
            };
            RoleFont {
                family,
                weight: font.weight,
                ..standard
            }
        })
    }

    fn name_of(&self, drawn: &DrawnFamily) -> String {
        let mut named = lock_ignoring_poison(&self.named);
        if let Some((name, _)) = named.iter().find(|(_, known)| known == drawn) {
            return name.clone();
        }
        let name = format!("{}#{}", drawn.name, named.len() + 1);
        named.push((name.clone(), drawn.clone()));
        name
    }

    fn faces_named(&self, name: &str) -> Option<Vec<FaceFile>> {
        (lock_ignoring_poison(&self.named).iter())
            .find(|(known, _)| known == name)
            .map(|(_, drawn)| drawn.faces.clone())
    }
}

impl FontSource for DrawnFamilies {
    fn family_faces(&self, family: &str) -> Result<Vec<FamilyFaces>, QueryFailure> {
        Ok((self.faces_named(family).into_iter())
            .map(|files| FamilyFaces {
                files,
                ..FamilyFaces::default()
            })
            .collect())
    }

    fn fallback_faces(
        &self,
        _character: char,
        _language: Option<&str>,
    ) -> Result<Vec<FaceFile>, QueryFailure> {
        Ok(Vec::new())
    }
}

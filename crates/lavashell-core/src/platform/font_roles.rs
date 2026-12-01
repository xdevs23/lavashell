// SPDX-License-Identifier: GPL-3.0-only
use crate::scene::{FeatureTag, FontFeature, FontFeatures, FontWeight};
use lavashell_enum_values::enum_with_values;

const SANS_SERIF: &str = "sans-serif";
const SERIF: &str = "serif";
const MONOSPACE: &str = "monospace";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum FontRole {
        Display,
        Headline,
        Title,
        Body,
        Label,
        Caption,
        Document,
        Code,
        Precise,
    }

    pub const ALL;
}

impl FontRole {
    #[must_use]
    pub fn standard_font(self) -> RoleFont {
        match self {
            Self::Display
            | Self::Headline
            | Self::Title
            | Self::Body
            | Self::Label
            | Self::Caption => RoleFont::new(SANS_SERIF),
            Self::Document => RoleFont::new(SERIF),
            Self::Code => RoleFont::new(MONOSPACE),
            Self::Precise => RoleFont::new(MONOSPACE).features([
                FontFeature::on(FeatureTag::TABULAR_FIGURES),
                FontFeature::on(FeatureTag::SLASHED_ZERO),
            ]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoleFont {
    pub family: String,
    pub weight: FontWeight,
    pub features: FontFeatures,
}

impl RoleFont {
    pub fn new(family: impl Into<String>) -> Self {
        Self {
            family: family.into(),
            weight: FontWeight::NORMAL,
            features: FontFeatures::default(),
        }
    }

    #[must_use]
    pub fn weight(self, weight: FontWeight) -> Self {
        Self { weight, ..self }
    }

    #[must_use]
    pub fn features(self, features: impl Into<FontFeatures>) -> Self {
        Self {
            features: features.into(),
            ..self
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontRoles {
    display: RoleFont,
    headline: RoleFont,
    title: RoleFont,
    body: RoleFont,
    label: RoleFont,
    caption: RoleFont,
    document: RoleFont,
    code: RoleFont,
    precise: RoleFont,
}

impl FontRoles {
    pub fn from_fn(mut font_of: impl FnMut(FontRole) -> RoleFont) -> Self {
        Self {
            display: font_of(FontRole::Display),
            headline: font_of(FontRole::Headline),
            title: font_of(FontRole::Title),
            body: font_of(FontRole::Body),
            label: font_of(FontRole::Label),
            caption: font_of(FontRole::Caption),
            document: font_of(FontRole::Document),
            code: font_of(FontRole::Code),
            precise: font_of(FontRole::Precise),
        }
    }

    #[must_use]
    pub fn get(&self, role: FontRole) -> &RoleFont {
        match role {
            FontRole::Display => &self.display,
            FontRole::Headline => &self.headline,
            FontRole::Title => &self.title,
            FontRole::Body => &self.body,
            FontRole::Label => &self.label,
            FontRole::Caption => &self.caption,
            FontRole::Document => &self.document,
            FontRole::Code => &self.code,
            FontRole::Precise => &self.precise,
        }
    }

    #[must_use]
    pub fn with(&self, role: FontRole, font: &RoleFont) -> Self {
        Self::from_fn(|each| if each == role { font } else { self.get(each) }.clone())
    }
}

impl Default for FontRoles {
    fn default() -> Self {
        Self::from_fn(FontRole::standard_font)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_roles_read_in_sans_serif_except_documents_code_and_precise_figures() {
        let roles = FontRoles::default();
        let families = FontRole::ALL.map(|role| roles.get(role).family.clone());
        assert_eq!(
            families,
            [
                "sans-serif",
                "sans-serif",
                "sans-serif",
                "sans-serif",
                "sans-serif",
                "sans-serif",
                "serif",
                "monospace",
                "monospace",
            ]
        );
    }

    #[test]
    fn only_the_precise_role_turns_on_tabular_figures_and_a_slashed_zero() {
        let roles = FontRoles::default();
        let with_features: Vec<_> = (FontRole::ALL.into_iter())
            .filter(|&role| !roles.get(role).features.is_empty())
            .collect();
        assert_eq!(with_features, [FontRole::Precise]);
        assert_eq!(
            *roles.get(FontRole::Precise).features,
            [
                FontFeature::on(FeatureTag::TABULAR_FIGURES),
                FontFeature::on(FeatureTag::SLASHED_ZERO),
            ]
        );
    }

    #[test]
    fn a_replaced_role_leaves_every_other_role_as_it_was() {
        let replaced = RoleFont::new("replaced");
        let roles = FontRoles::default().with(FontRole::Label, &replaced);
        for role in FontRole::ALL {
            let expected = if role == FontRole::Label {
                replaced.clone()
            } else {
                role.standard_font()
            };
            assert_eq!(roles.get(role), &expected);
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use super::warnings;
use crate::drawn_families::DrawnFamilies;
use crate::platform::TestError;
use crate::theme_fonts::{
    AppearanceFont, DrawnFamily, DrawnStyle, ProbeStyle, TextAppearance, ThemeFontProbe,
    ThemedFamilies, ThemedFamily, ThemedFont, face_file, read_themed_families,
};
use lavashell_core::platform::{FontRole, FontRoles, RoleFont};
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{
    AxisSetting, AxisTag, FaceBytes, FaceData, FaceFile, FamilyFaces, FontSource, Slope,
};

const SANS: &str = "/system/fonts/Sans.ttf";
const FLEX: &str = "/data/fonts/installed/5d1c9a/400-0.3";
const BODY: &str = "custom.font.reading";
const TITLE_ALIAS: &str = "variable-title-large";
const BOLD: f32 = 700.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the stand-in of AOSP refuses the read")]
struct Refused;

type AppearanceRead = Result<Option<AppearanceFont>, Refused>;
type DrawnFace = Result<DrawnStyle, Refused>;

struct StandInTheme {
    appearance_font: fn(TextAppearance) -> AppearanceRead,
    drawn_face: fn(&str, ProbeStyle) -> DrawnFace,
    matched_face: fn(&str) -> Option<FaceFile>,
    probed_families: Vec<String>,
}

impl ThemeFontProbe for StandInTheme {
    type Failure = Refused;

    fn appearance_font(&mut self, appearance: TextAppearance) -> AppearanceRead {
        (self.appearance_font)(appearance)
    }

    fn drawn_faces(
        &mut self,
        family: &str,
        styles: &[ProbeStyle],
    ) -> Result<Vec<DrawnStyle>, Refused> {
        self.probed_families.push(family.to_owned());
        (styles.iter())
            .map(|&style| (self.drawn_face)(family, style))
            .collect()
    }

    fn matched_face(&self, family: &str) -> Option<FaceFile> {
        (self.matched_face)(family)
    }
}

fn file(path: &str) -> FaceData {
    FaceData::File(path.into())
}

fn weighted(path: &str, weight: f32, italic: bool) -> FaceFile {
    let weight = AxisSetting {
        axis: AxisTag::WEIGHT,
        value: weight,
    };
    let slope = if italic {
        Slope::Italic
    } else {
        Slope::Upright
    };
    face_file(file(path), 0, [weight], slope)
}

fn sans() -> FaceFile {
    face_file(file(SANS), 0, [], Slope::Upright)
}

fn in_memory(bytes: &[u8]) -> FaceFile {
    face_file(
        FaceData::Memory(FaceBytes::new(bytes)),
        0,
        [],
        Slope::Upright,
    )
}

fn flex_at(style: ProbeStyle) -> FaceFile {
    let weight = if style.weight >= FontWeight::BOLD {
        BOLD
    } else {
        400.0
    };
    weighted(FLEX, weight, style.italic)
}

fn appearance_font(family: &str, weight: FontWeight) -> AppearanceFont {
    AppearanceFont {
        family: family.to_owned(),
        weight,
        italic: false,
    }
}

fn named_by_every_appearance(appearance: TextAppearance) -> AppearanceFont {
    match appearance {
        TextAppearance::ActionBarTitle => appearance_font(TITLE_ALIAS, FontWeight::NORMAL),
        TextAppearance::Plain => appearance_font(BODY, FontWeight::NORMAL),
        TextAppearance::WidgetButton => appearance_font("sans-serif", FontWeight::MEDIUM),
        _ => appearance_font("sans-serif", FontWeight::NORMAL),
    }
}

fn drawn_by_java(family: &str, style: ProbeStyle) -> DrawnStyle {
    DrawnStyle::Face(if family == TITLE_ALIAS {
        flex_at(style)
    } else {
        sans()
    })
}

fn matched_natively(family: &str) -> Option<FaceFile> {
    (family != TITLE_ALIAS).then(sans)
}

fn stand_in() -> StandInTheme {
    StandInTheme {
        appearance_font: |appearance| Ok(Some(named_by_every_appearance(appearance))),
        drawn_face: |family, style| Ok(drawn_by_java(family, style)),
        matched_face: matched_natively,
        probed_families: Vec::new(),
    }
}

fn flex_faces() -> Vec<FaceFile> {
    [(400.0, false), (400.0, true), (BOLD, false), (BOLD, true)]
        .map(|(weight, italic)| weighted(FLEX, weight, italic))
        .into()
}

fn named(name: &str, weight: FontWeight) -> ThemedFont {
    ThemedFont {
        family: ThemedFamily::Named(name.to_owned()),
        weight,
    }
}

#[test]
fn each_themed_role_reads_the_family_and_weight_its_text_appearance_names() {
    let families = read_themed_families(&mut stand_in());
    assert_eq!(
        families.font(FontRole::Body).cloned(),
        Some(named(BODY, FontWeight::NORMAL))
    );
    assert_eq!(
        families.font(FontRole::Display).cloned(),
        Some(named("sans-serif", FontWeight::NORMAL))
    );
    assert_eq!(
        families.font(FontRole::Label).cloned(),
        Some(named("sans-serif", FontWeight::MEDIUM))
    );
    for unthemed in [FontRole::Document, FontRole::Code, FontRole::Precise] {
        assert_eq!(families.font(unthemed), None);
    }
}

#[test]
fn a_family_that_aosp_draws_from_other_faces_than_the_native_matcher_carries_the_drawn_faces() {
    let families = read_themed_families(&mut stand_in());
    let drawn = DrawnFamily {
        name: TITLE_ALIAS.to_owned(),
        faces: flex_faces(),
    };
    assert_eq!(
        families.font(FontRole::Title).map(|font| &font.family),
        Some(&ThemedFamily::Drawn(drawn))
    );
}

#[test]
fn a_named_family_is_probed_once_and_a_drawn_one_twice_however_many_roles_name_them() {
    let mut theme = stand_in();
    let _families = read_themed_families(&mut theme);
    let mut probed = theme.probed_families;
    probed.sort_unstable();
    assert_eq!(probed, [BODY, "sans-serif", TITLE_ALIAS, TITLE_ALIAS]);
}

#[test]
fn a_family_aosp_draws_from_a_font_in_memory_carries_the_bytes_of_that_font() {
    let mut theme = StandInTheme {
        drawn_face: |family, style| {
            Ok(if family == BODY {
                DrawnStyle::Face(in_memory(BODY.as_bytes()))
            } else {
                drawn_by_java(family, style)
            })
        },
        ..stand_in()
    };
    let families = read_themed_families(&mut theme);
    let drawn = DrawnFamily {
        name: BODY.to_owned(),
        faces: vec![in_memory(BODY.as_bytes())],
    };
    assert_eq!(
        families.font(FontRole::Body).map(|font| &font.family),
        Some(&ThemedFamily::Drawn(drawn))
    );
}

#[test]
fn a_role_whose_appearance_names_no_family_or_fails_to_read_keeps_its_standard_font_and_warns()
-> Result<(), TestError> {
    let mut theme = StandInTheme {
        appearance_font: |appearance| match appearance {
            TextAppearance::WindowTitle => Ok(None),
            TextAppearance::Small => Err(Refused),
            other => Ok(Some(named_by_every_appearance(other))),
        },
        ..stand_in()
    };
    let mut families = ThemedFamilies::default();
    let warned = warnings(|| {
        families = read_themed_families(&mut theme);
        Ok(())
    })?;
    assert_eq!(warned.len(), 2);
    assert_eq!(families.font(FontRole::Display), None);
    assert_eq!(families.font(FontRole::Caption), None);
    assert_eq!(
        families.font(FontRole::Body).cloned(),
        Some(named(BODY, FontWeight::NORMAL))
    );
    Ok(())
}

#[test]
fn an_italic_appearance_warns_and_keeps_its_family_and_weight() -> Result<(), TestError> {
    let mut theme = StandInTheme {
        appearance_font: |appearance| {
            Ok(Some(AppearanceFont {
                italic: appearance == TextAppearance::DialogWindowTitle,
                ..named_by_every_appearance(appearance)
            }))
        },
        ..stand_in()
    };
    let mut families = ThemedFamilies::default();
    let warned = warnings(|| {
        families = read_themed_families(&mut theme);
        Ok(())
    })?;
    assert_eq!(warned.len(), 1);
    assert_eq!(
        families.font(FontRole::Headline).cloned(),
        Some(named("sans-serif", FontWeight::NORMAL))
    );
    Ok(())
}

#[test]
fn a_family_whose_faces_cannot_be_drawn_keeps_its_name_and_warns() -> Result<(), TestError> {
    let mut theme = StandInTheme {
        drawn_face: |family, style| match family {
            TITLE_ALIAS if style.weight >= FontWeight::BOLD => Err(Refused),
            BODY => Err(Refused),
            other => Ok(drawn_by_java(other, style)),
        },
        ..stand_in()
    };
    let mut families = ThemedFamilies::default();
    let warned = warnings(|| {
        families = read_themed_families(&mut theme);
        Ok(())
    })?;
    assert_eq!(warned.len(), 2);
    assert_eq!(
        families.font(FontRole::Title).cloned(),
        Some(named(TITLE_ALIAS, FontWeight::NORMAL))
    );
    assert_eq!(
        families.font(FontRole::Body).cloned(),
        Some(named(BODY, FontWeight::NORMAL))
    );
    Ok(())
}

#[test]
fn a_style_that_aosp_synthesizes_from_another_face_adds_no_face_to_the_drawn_family() {
    let mut theme = StandInTheme {
        drawn_face: |family, style| {
            Ok(if family == TITLE_ALIAS && style.italic {
                DrawnStyle::Synthesized
            } else {
                drawn_by_java(family, style)
            })
        },
        ..stand_in()
    };
    let families = read_themed_families(&mut theme);
    let upright = DrawnFamily {
        name: TITLE_ALIAS.to_owned(),
        faces: vec![weighted(FLEX, 400.0, false), weighted(FLEX, BOLD, false)],
    };
    assert_eq!(
        families.font(FontRole::Title).map(|font| &font.family),
        Some(&ThemedFamily::Drawn(upright))
    );
}

#[test]
fn a_family_whose_every_style_aosp_synthesizes_keeps_its_name_and_warns() -> Result<(), TestError> {
    let mut theme = StandInTheme {
        drawn_face: |family, style| {
            Ok(if family == TITLE_ALIAS {
                DrawnStyle::Synthesized
            } else {
                drawn_by_java(family, style)
            })
        },
        ..stand_in()
    };
    let mut families = ThemedFamilies::default();
    let warned = warnings(|| {
        families = read_themed_families(&mut theme);
        Ok(())
    })?;
    assert_eq!(warned.len(), 1);
    assert_eq!(
        families.font(FontRole::Title).cloned(),
        Some(named(TITLE_ALIAS, FontWeight::NORMAL))
    );
    Ok(())
}

fn drawn(faces: Vec<FaceFile>) -> ThemedFont {
    ThemedFont {
        family: ThemedFamily::Drawn(DrawnFamily {
            name: TITLE_ALIAS.to_owned(),
            faces,
        }),
        weight: FontWeight::SEMI_BOLD,
    }
}

fn themed(title: &ThemedFont) -> ThemedFamilies {
    ThemedFamilies::from_fn(|role| match role {
        FontRole::Body => Some(named(BODY, FontWeight::LIGHT)),
        FontRole::Title => Some(title.clone()),
        _ => None,
    })
}

#[test]
fn themed_fonts_name_their_roles_and_every_other_role_keeps_its_standard_font() {
    let drawn_families = DrawnFamilies::default();
    let roles = drawn_families.font_roles(&themed(&drawn(flex_faces())));
    let title = roles.get(FontRole::Title).family.clone();
    let expected = (FontRoles::default())
        .with(
            FontRole::Body,
            &RoleFont::new(BODY).weight(FontWeight::LIGHT),
        )
        .with(
            FontRole::Title,
            &RoleFont::new(title.clone()).weight(FontWeight::SEMI_BOLD),
        );
    assert_eq!(roles, expected);
    let families = drawn_families.family_faces(&title);
    let faces: Vec<_> = (families.into_iter().flatten())
        .map(|FamilyFaces { files, .. }| files)
        .collect();
    assert_eq!(faces, [flex_faces()]);
}

#[test]
fn drawn_faces_keep_their_family_name_and_other_faces_take_a_new_one() {
    let drawn_families = DrawnFamilies::default();
    let title_of = |faces| {
        (drawn_families.font_roles(&themed(&drawn(faces))))
            .get(FontRole::Title)
            .family
            .clone()
    };
    let first = title_of(flex_faces());
    assert_eq!(title_of(flex_faces()), first);
    let bold_only = vec![weighted(FLEX, BOLD, false)];
    let replaced = title_of(bold_only.clone());
    assert_ne!(replaced, first);
    assert_ne!(replaced, BODY);
    let faces_of = |name: &str| -> Vec<Vec<FaceFile>> {
        (drawn_families.family_faces(name).into_iter().flatten())
            .map(|family| family.files)
            .collect()
    };
    assert_eq!(faces_of(&first), [flex_faces()]);
    assert_eq!(faces_of(&replaced), [bold_only]);
    assert_eq!(faces_of(BODY), Vec::<Vec<FaceFile>>::new());
}

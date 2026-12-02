// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::FontRole;
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{AxisSetting, FaceData, FaceFile, Slope};
use lavashell_error_chain::message_chain;
use std::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAppearance {
    WindowTitle,
    DialogWindowTitle,
    ActionBarTitle,
    Plain,
    WidgetButton,
    Small,
}

impl TextAppearance {
    fn of_role(role: FontRole) -> Option<Self> {
        match role {
            FontRole::Display => Some(Self::WindowTitle),
            FontRole::Headline => Some(Self::DialogWindowTitle),
            FontRole::Title => Some(Self::ActionBarTitle),
            FontRole::Body => Some(Self::Plain),
            FontRole::Label => Some(Self::WidgetButton),
            FontRole::Caption => Some(Self::Small),
            FontRole::Document | FontRole::Code | FontRole::Precise => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppearanceFont {
    pub family: String,
    pub weight: FontWeight,
    pub italic: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProbeStyle {
    pub weight: FontWeight,
    pub italic: bool,
}

impl ProbeStyle {
    pub(crate) const NORMAL: Self = Self {
        weight: FontWeight::NORMAL,
        italic: false,
    };

    pub(crate) fn every_named() -> impl Iterator<Item = Self> {
        (FontWeight::NAMED.into_iter())
            .flat_map(|weight| [false, true].map(|italic| Self { weight, italic }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DrawnStyle {
    Face(FaceFile),
    Synthesized,
}

pub(crate) trait ThemeFontProbe {
    type Failure: Error + 'static;

    fn appearance_font(
        &mut self,
        appearance: TextAppearance,
    ) -> Result<Option<AppearanceFont>, Self::Failure>;

    fn drawn_faces(
        &mut self,
        family: &str,
        styles: &[ProbeStyle],
    ) -> Result<Vec<DrawnStyle>, Self::Failure>;

    fn matched_face(&self, family: &str) -> Option<FaceFile>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnFamily {
    pub(crate) name: String,
    pub(crate) faces: Vec<FaceFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemedFamily {
    Named(String),
    Drawn(DrawnFamily),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemedFont {
    pub family: ThemedFamily,
    pub weight: FontWeight,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemedFamilies(Vec<(FontRole, ThemedFont)>);

impl ThemedFamilies {
    pub fn from_fn(mut font_of: impl FnMut(FontRole) -> Option<ThemedFont>) -> Self {
        Self(
            (FontRole::ALL.into_iter())
                .filter_map(|role| font_of(role).map(|font| (role, font)))
                .collect(),
        )
    }

    #[must_use]
    pub fn font(&self, role: FontRole) -> Option<&ThemedFont> {
        (self.0.iter())
            .find(|(themed, _)| *themed == role)
            .map(|(_, font)| font)
    }
}

#[derive(Debug, thiserror::Error)]
enum UnreadFamily<F> {
    #[error("cannot read the font of the text appearance {0:?}")]
    Read(TextAppearance, #[source] F),
    #[error("the text appearance {0:?} names no font family")]
    Absent(TextAppearance),
}

#[derive(Debug, thiserror::Error)]
enum UndrawnFamily<F> {
    #[error("cannot shape a sample in the font family {family}")]
    Shaping {
        family: String,
        #[source]
        failure: F,
    },
    #[error(
        "AOSP synthesizes every style of the font family {0} instead of drawing it from a face"
    )]
    Synthesized(String),
}

pub(crate) fn face_file(
    data: FaceData,
    index: u32,
    settings: impl IntoIterator<Item = AxisSetting>,
    slope: Slope,
) -> FaceFile {
    let mut settings: Vec<_> = settings.into_iter().collect();
    settings.sort_unstable();
    FaceFile {
        data,
        index,
        named_instance: None,
        settings,
        slope: Some(slope),
    }
}

pub(crate) fn read_themed_families(probe: &mut impl ThemeFontProbe) -> ThemedFamilies {
    let mut resolved: Vec<(String, ThemedFamily)> = Vec::new();
    ThemedFamilies::from_fn(|role| {
        let appearance = TextAppearance::of_role(role)?;
        let font = appearance_font(probe, appearance)
            .inspect_err(|unread| {
                log::warn!(
                    "{}, so text in the {role:?} role uses its standard font",
                    message_chain(unread)
                );
            })
            .ok()?;
        if font.italic {
            log::warn!(
                "the text appearance {appearance:?} asks for italic text, which a font role \
                 does not carry, so text in the {role:?} role stays upright"
            );
        }
        let known = resolved.iter().find(|(name, _)| *name == font.family);
        let family = if let Some((_, family)) = known {
            family.clone()
        } else {
            let family = themed_family(probe, font.family.clone());
            resolved.push((font.family, family.clone()));
            family
        };
        Some(ThemedFont {
            family,
            weight: font.weight,
        })
    })
}

fn appearance_font<P: ThemeFontProbe>(
    probe: &mut P,
    appearance: TextAppearance,
) -> Result<AppearanceFont, UnreadFamily<P::Failure>> {
    (probe.appearance_font(appearance))
        .map_err(|failure| UnreadFamily::Read(appearance, failure))?
        .ok_or(UnreadFamily::Absent(appearance))
}

fn themed_family(probe: &mut impl ThemeFontProbe, name: String) -> ThemedFamily {
    match drawn_faces(probe, &name) {
        Ok(None) => ThemedFamily::Named(name),
        Ok(Some(faces)) => ThemedFamily::Drawn(DrawnFamily { name, faces }),
        Err(undrawn) => {
            log::warn!(
                "{}, so text uses the faces that the system font matcher finds for the name",
                message_chain(&undrawn)
            );
            ThemedFamily::Named(name)
        }
    }
}

fn drawn_faces<P: ThemeFontProbe>(
    probe: &mut P,
    name: &str,
) -> Result<Option<Vec<FaceFile>>, UndrawnFamily<P::Failure>> {
    let undrawn = |failure| UndrawnFamily::Shaping {
        family: name.to_owned(),
        failure,
    };
    let normal = (probe.drawn_faces(name, &[ProbeStyle::NORMAL])).map_err(undrawn)?;
    if probe
        .matched_face(name)
        .is_some_and(|matched| normal == [DrawnStyle::Face(matched)])
    {
        return Ok(None);
    }
    let styles: Vec<_> = ProbeStyle::every_named().collect();
    let mut faces: Vec<FaceFile> = Vec::new();
    for drawn in probe.drawn_faces(name, &styles).map_err(undrawn)? {
        match drawn {
            DrawnStyle::Face(face) if !faces.contains(&face) => faces.push(face),
            DrawnStyle::Face(_) | DrawnStyle::Synthesized => {}
        }
    }
    if faces.is_empty() {
        return Err(UndrawnFamily::Synthesized(name.to_owned()));
    }
    Ok(Some(faces))
}

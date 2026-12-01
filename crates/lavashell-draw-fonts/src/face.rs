// SPDX-License-Identifier: GPL-3.0-only
use crate::axis::{AxisSetting, AxisTag};
use crate::error::FontError;
use crate::matching::{FaceStyle, FaceTraits, FaceWeight, Slope, Slopes, Span};
use crate::web_font::decompress_to_sfnt;
use skrifa::Tag;
use skrifa::font::attribute::{Attributes, Style};
use skrifa::font::{Blob, Font, Variation};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FaceFile {
    pub path: PathBuf,
    pub index: u32,
    pub named_instance: Option<u32>,
    pub settings: Vec<AxisSetting>,
    pub slope: Option<Slope>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceId(FaceListing);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FaceListing {
    Registered(usize),
    System(usize),
}

impl FaceId {
    pub(crate) const fn registered(position: usize) -> Self {
        Self(FaceListing::Registered(position))
    }

    pub(crate) const fn system(position: usize) -> Self {
        Self(FaceListing::System(position))
    }
}

#[derive(Clone)]
pub struct FontFace {
    data: Blob,
    index: u32,
    font: Font,
    traits: FaceTraits,
    settings: Vec<AxisSetting>,
}

#[derive(Clone)]
pub struct FontInstance {
    face: FontFace,
    id: FaceId,
    location: Vec<AxisSetting>,
    weight: FaceWeight,
    slope: Slope,
}

impl FaceFile {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, index: u32) -> Self {
        Self {
            path: path.into(),
            index,
            named_instance: None,
            settings: Vec::new(),
            slope: None,
        }
    }
}

impl FontFace {
    pub fn new(data: impl Into<Arc<[u8]>>, index: u32) -> Result<Self, FontError> {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(data.into());
        Self::decode(Blob::from(data), index, None, &[], None)
    }

    pub(crate) fn read(file: &FaceFile) -> Result<Self, FontError> {
        let data = std::fs::read(&file.path).map_err(|source| FontError::ReadFaceFile {
            file: file.clone(),
            source,
        })?;
        Self::decode(
            data.into(),
            file.index,
            file.named_instance,
            &file.settings,
            file.slope,
        )
        .map_err(|source| FontError::DecodeFaceFile {
            file: file.clone(),
            source: Box::new(source),
        })
    }

    fn decode(
        data: Blob,
        index: u32,
        named_instance: Option<u32>,
        file_settings: &[AxisSetting],
        file_slope: Option<Slope>,
    ) -> Result<Self, FontError> {
        let data =
            decompress_to_sfnt(data).map_err(|format| FontError::DecompressWebFont { format })?;
        let font = Font::new(data.clone(), index).ok_or(FontError::DecodeFace { index })?;
        let named = (named_instance.and_then(|instance| font.named_instances().get(instance)))
            .map(|instance| instance.variations().map(setting_of).collect::<Vec<_>>());
        let mut settings: Vec<AxisSetting> = (named.into_iter().flatten())
            .filter(|named| !file_settings.iter().any(|set| set.axis == named.axis))
            .chain(file_settings.iter().copied())
            .collect();
        settings.sort_unstable();
        let traits = traits_of(&font, &settings, file_slope);
        Ok(Self {
            data,
            index,
            font,
            traits,
            settings,
        })
    }

    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    #[must_use]
    pub fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn traits(&self) -> &FaceTraits {
        &self.traits
    }

    fn is_axis_default(&self, setting: AxisSetting) -> bool {
        (self.font.axes().get_by_tag(Tag::new(&setting.axis.0)))
            .is_some_and(|axis| axis.default_value().total_cmp(&setting.value).is_eq())
    }

    pub(crate) fn maps(&self, character: char) -> bool {
        self.font.charmap().map_unicode(character).is_some()
    }

    pub(crate) fn instance(&self, id: FaceId, style: FaceStyle) -> FontInstance {
        let traits = &self.traits;
        let slope = traits.slopes.closest(style.slope);
        let free = [
            (
                AxisTag::WEIGHT,
                traits.weight.variable_value(style.weight.value()),
            ),
            (AxisTag::WIDTH, traits.width_at_normal()),
            (
                AxisTag::ITALIC,
                (traits.slopes.italic_axis && slope == Slope::Italic).then_some(1.0),
            ),
            (
                AxisTag::SLANT,
                (slope == Slope::Oblique)
                    .then(|| traits.slopes.oblique_slant())
                    .flatten(),
            ),
        ];
        let free = (free.into_iter())
            .filter_map(|(axis, value)| value.map(|value| AxisSetting { axis, value }));
        FontInstance {
            face: self.clone(),
            id,
            location: (self.settings.iter().copied().chain(free))
                .filter(|setting| !self.is_axis_default(*setting))
                .collect(),
            weight: FaceWeight::new(traits.weight.value_at(style.weight.value())),
            slope,
        }
    }
}

impl FontInstance {
    #[must_use]
    pub fn id(&self) -> FaceId {
        self.id
    }

    #[must_use]
    pub fn face(&self) -> &FontFace {
        &self.face
    }

    #[must_use]
    pub fn location(&self) -> &[AxisSetting] {
        &self.location
    }

    #[must_use]
    pub fn font(&self) -> Font {
        (self.face.font.instance_builder())
            .variations(self.location.iter().copied().map(variation_of))
            .build()
    }

    #[must_use]
    pub fn weight(&self) -> FaceWeight {
        self.weight
    }

    #[must_use]
    pub fn slope(&self) -> Slope {
        self.slope
    }

    #[must_use]
    pub fn maps(&self, character: char) -> bool {
        self.face.maps(character)
    }
}

fn traits_of(font: &Font, settings: &[AxisSetting], file_slope: Option<Slope>) -> FaceTraits {
    let attributes = Attributes::from_variations(font, settings.iter().copied().map(variation_of));
    let axes = font.axes();
    let set = |axis| settings.iter().find(|setting| setting.axis == axis);
    let free_axis = |axis: AxisTag| {
        (set(axis).is_none())
            .then(|| axes.get_by_tag(Tag::new(&axis.0)))
            .flatten()
            .map(|axis| Span::Axis {
                min: axis.min_value(),
                max: axis.max_value(),
            })
    };
    let span = |axis, default| {
        free_axis(axis).unwrap_or(Span::Fixed(set(axis).map_or(default, |set| set.value)))
    };
    let set_slope = match (set(AxisTag::ITALIC), set(AxisTag::SLANT)) {
        (Some(italic), _) if italic.value > 0.0 => Some(Slope::Italic),
        (_, Some(slant)) if slant.value != 0.0 => Some(Slope::Oblique),
        _ => None,
    };
    FaceTraits {
        weight: span(AxisTag::WEIGHT, attributes.weight.value()),
        width: span(AxisTag::WIDTH, attributes.width.percentage()),
        slopes: file_slope.map_or_else(
            || Slopes {
                italic_axis: free_axis(AxisTag::ITALIC).is_some(),
                slant_axis: free_axis(AxisTag::SLANT),
                ..Slopes::fixed(set_slope.unwrap_or(slope_of(attributes.style)))
            },
            Slopes::fixed,
        ),
    }
}

fn slope_of(style: Style) -> Slope {
    match style {
        Style::Normal => Slope::Upright,
        Style::Italic => Slope::Italic,
        Style::Oblique(_) => Slope::Oblique,
    }
}

fn setting_of(variation: Variation) -> AxisSetting {
    AxisSetting {
        axis: AxisTag(variation.tag.to_be_bytes()),
        value: variation.value,
    }
}

fn variation_of(setting: AxisSetting) -> Variation {
    Variation::new(Tag::new(&setting.axis.0), setting.value)
}

impl fmt::Display for FaceFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (face {})", self.path.display(), self.index)
    }
}

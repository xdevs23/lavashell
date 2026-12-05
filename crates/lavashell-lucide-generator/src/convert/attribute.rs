// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/SVG2/attindex.html
use super::ConvertError;
use super::element::Element;
use lavashell_enum_values::enum_with_values;
use roxmltree::Node;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use svgtypes::{Length, LengthUnit};

pub const INHERIT: &str = "inherit";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Attribute {
        Id,
        Class,
        Width,
        Height,
        ViewBox,
        Fill,
        FillOpacity,
        Stroke,
        StrokeOpacity,
        StrokeWidth,
        StrokeLinecap,
        StrokeLinejoin,
        StrokeDasharray,
        Transform,
        Opacity,
        ClipPath,
        Mask,
        Filter,
        MixBlendMode,
        Isolation,
        D,
        X,
        Y,
        Rx,
        Ry,
        Cx,
        Cy,
        R,
        X1,
        Y1,
        X2,
        Y2,
        Points,
    }

    const ALL;
}

impl Attribute {
    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|attribute| attribute.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Class => "class",
            Self::Width => "width",
            Self::Height => "height",
            Self::ViewBox => "viewBox",
            Self::Fill => "fill",
            Self::FillOpacity => "fill-opacity",
            Self::Stroke => "stroke",
            Self::StrokeOpacity => "stroke-opacity",
            Self::StrokeWidth => "stroke-width",
            Self::StrokeLinecap => "stroke-linecap",
            Self::StrokeLinejoin => "stroke-linejoin",
            Self::StrokeDasharray => "stroke-dasharray",
            Self::Transform => "transform",
            Self::Opacity => "opacity",
            Self::ClipPath => "clip-path",
            Self::Mask => "mask",
            Self::Filter => "filter",
            Self::MixBlendMode => "mix-blend-mode",
            Self::Isolation => "isolation",
            Self::D => "d",
            Self::X => "x",
            Self::Y => "y",
            Self::Rx => "rx",
            Self::Ry => "ry",
            Self::Cx => "cx",
            Self::Cy => "cy",
            Self::R => "r",
            Self::X1 => "x1",
            Self::Y1 => "y1",
            Self::X2 => "x2",
            Self::Y2 => "y2",
            Self::Points => "points",
        }
    }
}

impl fmt::Display for Attribute {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

pub struct Attributes<'document> {
    values: BTreeMap<Attribute, &'document str>,
}

impl<'document> Attributes<'document> {
    pub fn read(node: Node<'document, '_>, element: Element) -> Result<Self, ConvertError> {
        let unsupported = |name: &str| ConvertError::UnsupportedAttribute {
            attribute: name.to_owned(),
        };
        let values = node
            .attributes()
            .map(|attribute| {
                let name = attribute.name();
                Attribute::named(name)
                    .filter(|known| attribute.namespace().is_none() && element.accepts(*known))
                    .map(|known| (known, attribute.value()))
                    .ok_or_else(|| unsupported(name))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { values })
    }

    pub fn text(&self, attribute: Attribute) -> Option<&'document str> {
        self.values.get(&attribute).copied()
    }

    pub fn present(&self) -> impl Iterator<Item = (Attribute, &'document str)> {
        self.values
            .iter()
            .map(|(attribute, value)| (*attribute, *value))
    }

    pub fn length(&self, attribute: Attribute) -> Result<Option<f64>, ConvertError> {
        self.text(attribute)
            .map(|text| user_length(attribute, text))
            .transpose()
    }

    pub fn length_or_zero(&self, attribute: Attribute) -> Result<f64, ConvertError> {
        Ok(self.length(attribute)?.unwrap_or(0.0))
    }
}

pub fn user_length(attribute: Attribute, text: &str) -> Result<f64, ConvertError> {
    match Length::from_str(text)
        .map_err(|source| ConvertError::ParseAttribute { attribute, source })?
    {
        Length {
            number,
            unit: LengthUnit::None | LengthUnit::Px,
        } => Ok(number),
        Length { .. } => Err(ConvertError::Unit { attribute }),
    }
}

pub fn is_positive(length: f64) -> bool {
    length.is_finite() && length > 0.0
}

// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/SVG2/painting.html
use super::ConvertError;
use super::attribute::{Attribute, Attributes, INHERIT, is_positive, user_length};
use kurbo::Affine;
use std::str::FromStr;
use svgtypes::{LengthListParser, Number, Transform};

const OPAQUE_ALPHA: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paint {
    None,
    Solid,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dashes {
    Solid,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineEnd {
    Round,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    fill: Paint,
    fill_opacity: f64,
    stroke: Paint,
    stroke_opacity: f64,
    stroke_width: f64,
    linecap: LineEnd,
    linejoin: LineEnd,
    dashes: Dashes,
    transform: Affine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Painting {
    pub filled: bool,
    pub stroke_width: Option<f64>,
}

impl Style {
    pub const INITIAL: Self = Self {
        fill: Paint::Solid,
        fill_opacity: 1.0,
        stroke: Paint::None,
        stroke_opacity: 1.0,
        stroke_width: 1.0,
        linecap: LineEnd::Other,
        linejoin: LineEnd::Other,
        dashes: Dashes::Solid,
        transform: Affine::IDENTITY,
    };

    pub fn inherit(&self, attributes: &Attributes<'_>) -> Result<Self, ConvertError> {
        let mut style = *self;
        for (attribute, text) in attributes.present() {
            if text.trim() != INHERIT {
                style.apply(attribute, text)?;
            }
        }
        Ok(style)
    }

    fn apply(&mut self, attribute: Attribute, text: &str) -> Result<(), ConvertError> {
        match attribute {
            Attribute::Fill => self.fill = Paint::parse(attribute, text)?,
            Attribute::FillOpacity => self.fill_opacity = number(attribute, text)?,
            Attribute::Stroke => self.stroke = Paint::parse(attribute, text)?,
            Attribute::StrokeOpacity => self.stroke_opacity = number(attribute, text)?,
            Attribute::StrokeWidth => self.stroke_width = user_length(attribute, text)?,
            Attribute::StrokeLinecap => self.linecap = LineEnd::parse(text),
            Attribute::StrokeLinejoin => self.linejoin = LineEnd::parse(text),
            Attribute::StrokeDasharray => self.dashes = Dashes::parse(attribute, text)?,
            Attribute::Transform => self.transform *= transform(attribute, text)?,
            Attribute::Opacity => {
                if number(attribute, text)? < 1.0 {
                    return Err(ConvertError::GroupEffect);
                }
            }
            Attribute::ClipPath | Attribute::Mask | Attribute::Filter => {
                group_effect_unless(text, "none")?;
            }
            Attribute::MixBlendMode => group_effect_unless(text, "normal")?,
            Attribute::Isolation => group_effect_unless(text, "auto")?,
            Attribute::Id
            | Attribute::Class
            | Attribute::Width
            | Attribute::Height
            | Attribute::ViewBox
            | Attribute::D
            | Attribute::X
            | Attribute::Y
            | Attribute::Rx
            | Attribute::Ry
            | Attribute::Cx
            | Attribute::Cy
            | Attribute::R
            | Attribute::X1
            | Attribute::Y1
            | Attribute::X2
            | Attribute::Y2
            | Attribute::Points => {}
        }
        Ok(())
    }

    pub fn painting(&self) -> Result<Painting, ConvertError> {
        let filled = self.fill != Paint::None;
        let stroked = self.stroke != Paint::None && is_positive(self.stroke_width);
        if (filled || stroked) && self.transform != Affine::IDENTITY {
            return Err(ConvertError::Transformed);
        }
        if filled {
            solid(self.fill, self.fill_opacity)?;
        }
        if stroked {
            solid(self.stroke, self.stroke_opacity)?;
            if self.dashes == Dashes::Dashed
                || self.linecap != LineEnd::Round
                || self.linejoin != LineEnd::Round
            {
                return Err(ConvertError::StrokeStyle);
            }
        }
        Ok(Painting {
            filled,
            stroke_width: stroked.then_some(self.stroke_width),
        })
    }
}

impl Paint {
    fn parse(attribute: Attribute, text: &str) -> Result<Self, ConvertError> {
        match svgtypes::Paint::from_str(text)
            .map_err(|source| ConvertError::ParseAttribute { attribute, source })?
        {
            svgtypes::Paint::None => Ok(Self::None),
            svgtypes::Paint::CurrentColor => Ok(Self::Solid),
            svgtypes::Paint::Color(color) if color.alpha == OPAQUE_ALPHA => Ok(Self::Solid),
            svgtypes::Paint::Color(_)
            | svgtypes::Paint::Inherit
            | svgtypes::Paint::FuncIRI(..)
            | svgtypes::Paint::ContextFill
            | svgtypes::Paint::ContextStroke => Ok(Self::Other),
        }
    }
}

impl Dashes {
    fn parse(attribute: Attribute, text: &str) -> Result<Self, ConvertError> {
        if text.trim() == "none" {
            return Ok(Self::Solid);
        }
        let mut dashes = Self::Solid;
        for length in LengthListParser::from(text) {
            let length =
                length.map_err(|source| ConvertError::ParseAttribute { attribute, source })?;
            if length.number.abs() > 0.0 {
                dashes = Self::Dashed;
            }
        }
        Ok(dashes)
    }
}

impl LineEnd {
    fn parse(text: &str) -> Self {
        if text.trim() == "round" {
            Self::Round
        } else {
            Self::Other
        }
    }
}

fn solid(paint: Paint, opacity: f64) -> Result<(), ConvertError> {
    if paint == Paint::Solid && opacity >= 1.0 {
        Ok(())
    } else {
        Err(ConvertError::Paint)
    }
}

fn group_effect_unless(text: &str, neutral: &str) -> Result<(), ConvertError> {
    if text.trim() == neutral {
        Ok(())
    } else {
        Err(ConvertError::GroupEffect)
    }
}

fn number(attribute: Attribute, text: &str) -> Result<f64, ConvertError> {
    Number::from_str(text)
        .map(|Number(number)| number)
        .map_err(|source| ConvertError::ParseAttribute { attribute, source })
}

fn transform(attribute: Attribute, text: &str) -> Result<Affine, ConvertError> {
    let Transform { a, b, c, d, e, f } = Transform::from_str(text)
        .map_err(|source| ConvertError::ParseAttribute { attribute, source })?;
    Ok(Affine::new([a, b, c, d, e, f]))
}

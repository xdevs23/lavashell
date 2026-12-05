// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/SVG2/eltindex.html
use super::ConvertError;
use super::attribute::Attribute;
use lavashell_enum_values::enum_with_values;
use roxmltree::Node;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

const NOT_RENDERED: [&str; 12] = [
    "clipPath",
    "defs",
    "desc",
    "filter",
    "linearGradient",
    "marker",
    "mask",
    "metadata",
    "pattern",
    "radialGradient",
    "symbol",
    "title",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Svg,
    Group,
    Shape(Shape),
    NotRendered,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Shape {
        Path,
        Rect,
        Circle,
        Ellipse,
        Line,
        Polyline,
        Polygon,
    }

    const ALL;
}

impl Element {
    pub fn of(node: Node<'_, '_>) -> Result<Self, ConvertError> {
        let tag = node.tag_name();
        let name = tag.name();
        let element = match name {
            "svg" => Some(Self::Svg),
            "g" => Some(Self::Group),
            _ if NOT_RENDERED.contains(&name) => Some(Self::NotRendered),
            _ => Shape::named(name).map(Self::Shape),
        };
        element
            .filter(|_| tag.namespace() == Some(SVG_NAMESPACE))
            .ok_or_else(|| ConvertError::Unsupported {
                element: name.to_owned(),
            })
    }

    pub fn accepts(self, attribute: Attribute) -> bool {
        match attribute {
            Attribute::Width | Attribute::Height => {
                matches!(self, Self::Svg | Self::Shape(Shape::Rect))
            }
            Attribute::ViewBox => self == Self::Svg,
            Attribute::D => self == Self::Shape(Shape::Path),
            Attribute::X | Attribute::Y => self == Self::Shape(Shape::Rect),
            Attribute::Rx | Attribute::Ry => {
                matches!(self, Self::Shape(Shape::Rect | Shape::Ellipse))
            }
            Attribute::Cx | Attribute::Cy => {
                matches!(self, Self::Shape(Shape::Circle | Shape::Ellipse))
            }
            Attribute::R => self == Self::Shape(Shape::Circle),
            Attribute::X1 | Attribute::Y1 | Attribute::X2 | Attribute::Y2 => {
                self == Self::Shape(Shape::Line)
            }
            Attribute::Points => {
                matches!(self, Self::Shape(Shape::Polyline | Shape::Polygon))
            }
            Attribute::Id
            | Attribute::Class
            | Attribute::Fill
            | Attribute::FillOpacity
            | Attribute::Stroke
            | Attribute::StrokeOpacity
            | Attribute::StrokeWidth
            | Attribute::StrokeLinecap
            | Attribute::StrokeLinejoin
            | Attribute::StrokeDasharray
            | Attribute::Transform
            | Attribute::Opacity
            | Attribute::ClipPath
            | Attribute::Mask
            | Attribute::Filter
            | Attribute::MixBlendMode
            | Attribute::Isolation => self != Self::NotRendered,
        }
    }
}

impl Shape {
    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shape| shape.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Rect => "rect",
            Self::Circle => "circle",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
            Self::Polyline => "polyline",
            Self::Polygon => "polygon",
        }
    }
}

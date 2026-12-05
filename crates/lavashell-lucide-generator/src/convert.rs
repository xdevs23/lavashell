// SPDX-License-Identifier: GPL-3.0-only
use crate::outline::{Converted, GridSize, Outline};
use attribute::{Attribute, Attributes, is_positive};
use element::{Element, Shape};
use outlines::outlines;
use roxmltree::{Document, Node};
use std::str::FromStr;
use style::Style;
use svgtypes::{ViewBox, ViewBoxError};
use thiserror::Error;

mod attribute;
mod element;
mod outlines;
mod shape;
mod style;

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("the file is not XML that can be parsed")]
    ParseXml(#[from] roxmltree::Error),
    #[error("the root element is not an SVG element")]
    NotSvg,
    #[error("the value of the attribute {attribute} cannot be parsed")]
    ParseAttribute {
        attribute: Attribute,
        source: svgtypes::Error,
    },
    #[error("the view box cannot be parsed")]
    ParseViewBox(#[source] ViewBoxError),
    #[error("the attribute {attribute} has a unit other than pixels")]
    Unit { attribute: Attribute },
    #[error("the file has no positive width and height")]
    Size,
    #[error("a coordinate is not a finite number")]
    NotFinite,
    #[error("a shape is transformed")]
    Transformed,
    #[error("a shape is painted with something other than an opaque color")]
    Paint,
    #[error("a stroke is dashed or lacks round caps and joins")]
    StrokeStyle,
    #[error("a group has an opacity, a blend mode, a clip path, a mask or a filter")]
    GroupEffect,
    #[error("the file contains the element {element}, which is no group or basic shape")]
    Unsupported { element: String },
    #[error("an element has the attribute {attribute}, which the conversion does not read")]
    UnsupportedAttribute { attribute: String },
    #[error("the file contains nothing to draw")]
    Empty,
}

pub fn convert(svg: &str) -> Result<Converted, ConvertError> {
    let document = Document::parse(svg)?;
    let root = document.root_element();
    if !matches!(Element::of(root), Ok(Element::Svg)) {
        return Err(ConvertError::NotSvg);
    }
    let attributes = Attributes::read(root, Element::Svg)?;
    let grid = grid_size(&attributes)?;
    let mut paths = Vec::new();
    group_paths(root, &Style::INITIAL.inherit(&attributes)?, &mut paths)?;
    if paths.is_empty() {
        return Err(ConvertError::Empty);
    }
    Ok(Converted { grid, paths })
}

fn grid_size(attributes: &Attributes<'_>) -> Result<GridSize, ConvertError> {
    let view_box = (attributes.text(Attribute::ViewBox))
        .map(ViewBox::from_str)
        .transpose()
        .map_err(ConvertError::ParseViewBox)?;
    let width = attributes.length(Attribute::Width)?;
    let height = attributes.length(Attribute::Height)?;
    let grid = match (width, height, view_box) {
        (Some(width), Some(height), _) => GridSize { width, height },
        (width, height, Some(view_box)) => GridSize {
            width: width.unwrap_or(view_box.w),
            height: height.unwrap_or(view_box.h),
        },
        (_, _, None) => return Err(ConvertError::Size),
    };
    if !(is_positive(grid.width) && is_positive(grid.height)) {
        return Err(ConvertError::Size);
    }
    if view_box.is_some_and(|view_box| view_box != ViewBox::new(0.0, 0.0, grid.width, grid.height))
    {
        return Err(ConvertError::Transformed);
    }
    Ok(grid)
}

fn group_paths(
    group: Node<'_, '_>,
    style: &Style,
    paths: &mut Vec<Outline>,
) -> Result<(), ConvertError> {
    for node in group.children().filter(Node::is_element) {
        let element = Element::of(node)?;
        match element {
            Element::Svg => {
                return Err(ConvertError::Unsupported {
                    element: node.tag_name().name().to_owned(),
                });
            }
            Element::NotRendered => {}
            Element::Group => {
                let attributes = Attributes::read(node, element)?;
                group_paths(node, &style.inherit(&attributes)?, paths)?;
            }
            Element::Shape(shape) => {
                let attributes = Attributes::read(node, element)?;
                shape_paths(shape, &attributes, &style.inherit(&attributes)?, paths)?;
            }
        }
    }
    Ok(())
}

fn shape_paths(
    shape: Shape,
    attributes: &Attributes<'_>,
    style: &Style,
    paths: &mut Vec<Outline>,
) -> Result<(), ConvertError> {
    let Some(path) = shape.path(attributes)? else {
        return Ok(());
    };
    let painting = style.painting()?;
    if painting.filled {
        for outline in outlines(&path, None)? {
            paths.push(Outline {
                closed: true,
                ..outline
            });
        }
    }
    if let Some(width) = painting.stroke_width {
        paths.extend(outlines(&path, Some(width))?);
    }
    Ok(())
}

#[cfg(test)]
mod tests;

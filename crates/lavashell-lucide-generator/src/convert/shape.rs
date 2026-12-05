// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/SVG2/shapes.html
use super::ConvertError;
use super::attribute::{Attribute, Attributes, is_positive};
use super::element::Shape;
use kurbo::{Arc, BezPath, Point, SvgArc, Vec2};
use svgtypes::{PointsParser, SimplePathSegment, SimplifyingPathParser};

// https://github.com/linebender/svgtypes/blob/fa62387aea54d7af49ad65b47bca8d731136dd56/src/path.rs#L986
const PATH_DATA_ARC_TOLERANCE: f64 = 0.1;

impl Shape {
    pub fn path(self, attributes: &Attributes<'_>) -> Result<Option<BezPath>, ConvertError> {
        match self {
            Self::Path => attributes.text(Attribute::D).map(path_data).transpose(),
            Self::Rect => rect(attributes),
            Self::Circle => circle(attributes),
            Self::Ellipse => ellipse(attributes),
            Self::Line => line(attributes).map(Some),
            Self::Polyline => Ok(points(attributes)),
            Self::Polygon => Ok(points(attributes).map(|mut path| {
                path.close_path();
                path
            })),
        }
    }
}

fn path_data(text: &str) -> Result<BezPath, ConvertError> {
    let mut path = BezPath::new();
    for segment in SimplifyingPathParser::from(text) {
        match segment.map_err(|source| ConvertError::ParseAttribute {
            attribute: Attribute::D,
            source,
        })? {
            SimplePathSegment::MoveTo { x, y } => path.move_to((x, y)),
            SimplePathSegment::LineTo { x, y } => path.line_to((x, y)),
            SimplePathSegment::Quadratic { x1, y1, x, y } => path.quad_to((x1, y1), (x, y)),
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => path.curve_to((x1, y1), (x2, y2), (x, y)),
            SimplePathSegment::ClosePath => path.close_path(),
        }
    }
    Ok(path)
}

fn rect(attributes: &Attributes<'_>) -> Result<Option<BezPath>, ConvertError> {
    let width = attributes.length_or_zero(Attribute::Width)?;
    let height = attributes.length_or_zero(Attribute::Height)?;
    if !(is_positive(width) && is_positive(height)) {
        return Ok(None);
    }
    let left = attributes.length_or_zero(Attribute::X)?;
    let top = attributes.length_or_zero(Attribute::Y)?;
    let (right, bottom) = (left + width, top + height);
    let radii = radii(attributes)?;
    let radii = Vec2::new(radii.x.min(width / 2.0), radii.y.min(height / 2.0));
    let mut path = BezPath::new();
    if radii.x <= 0.0 {
        path.move_to((left, top));
        path.line_to((right, top));
        path.line_to((right, bottom));
        path.line_to((left, bottom));
        path.close_path();
        return Ok(Some(path));
    }
    path.move_to((left + radii.x, top));
    let corners = [
        ((right - radii.x, top), (right, top + radii.y)),
        ((right, bottom - radii.y), (right - radii.x, bottom)),
        ((left + radii.x, bottom), (left, bottom - radii.y)),
        ((left, top + radii.y), (left + radii.x, top)),
    ];
    for (side_end, corner_end) in corners {
        path.line_to(side_end);
        arc_to(
            &mut path,
            Point::from(side_end),
            Point::from(corner_end),
            radii,
        );
    }
    path.close_path();
    Ok(Some(path))
}

fn circle(attributes: &Attributes<'_>) -> Result<Option<BezPath>, ConvertError> {
    let radius = attributes.length_or_zero(Attribute::R)?;
    if !is_positive(radius) {
        return Ok(None);
    }
    Ok(Some(ellipse_path(
        center(attributes)?,
        Vec2::new(radius, radius),
    )))
}

fn ellipse(attributes: &Attributes<'_>) -> Result<Option<BezPath>, ConvertError> {
    let radii = radii(attributes)?;
    if !(is_positive(radii.x) && is_positive(radii.y)) {
        return Ok(None);
    }
    Ok(Some(ellipse_path(center(attributes)?, radii)))
}

fn line(attributes: &Attributes<'_>) -> Result<BezPath, ConvertError> {
    let mut path = BezPath::new();
    path.move_to((
        attributes.length_or_zero(Attribute::X1)?,
        attributes.length_or_zero(Attribute::Y1)?,
    ));
    path.line_to((
        attributes.length_or_zero(Attribute::X2)?,
        attributes.length_or_zero(Attribute::Y2)?,
    ));
    Ok(path)
}

fn points(attributes: &Attributes<'_>) -> Option<BezPath> {
    let points: Vec<Point> = PointsParser::from(attributes.text(Attribute::Points)?)
        .map(Point::from)
        .collect();
    let [first, lines @ ..] = points.as_slice() else {
        return None;
    };
    (!lines.is_empty()).then(|| {
        let mut path = BezPath::new();
        path.move_to(*first);
        for point in lines {
            path.line_to(*point);
        }
        path
    })
}

fn center(attributes: &Attributes<'_>) -> Result<Point, ConvertError> {
    Ok(Point::new(
        attributes.length_or_zero(Attribute::Cx)?,
        attributes.length_or_zero(Attribute::Cy)?,
    ))
}

fn radii(attributes: &Attributes<'_>) -> Result<Vec2, ConvertError> {
    let horizontal = non_negative(attributes.length(Attribute::Rx)?);
    let vertical = non_negative(attributes.length(Attribute::Ry)?);
    Ok(match (horizontal, vertical) {
        (None, None) => Vec2::ZERO,
        (Some(radius), None) | (None, Some(radius)) => Vec2::new(radius, radius),
        (Some(x), Some(y)) => Vec2::new(x, y),
    })
}

fn non_negative(radius: Option<f64>) -> Option<f64> {
    radius.filter(|radius| !radius.is_sign_negative())
}

fn ellipse_path(center: Point, radii: Vec2) -> BezPath {
    let mut path = BezPath::new();
    let quadrants = [
        center + Vec2::new(0.0, radii.y),
        center - Vec2::new(radii.x, 0.0),
        center - Vec2::new(0.0, radii.y),
        center + Vec2::new(radii.x, 0.0),
    ];
    let mut from = center + Vec2::new(radii.x, 0.0);
    path.move_to(from);
    for to in quadrants {
        arc_to(&mut path, from, to, radii);
        from = to;
    }
    path.close_path();
    path
}

fn arc_to(path: &mut BezPath, from: Point, to: Point, radii: Vec2) {
    let arc = SvgArc {
        from,
        to,
        radii,
        x_rotation: 0.0,
        large_arc: false,
        sweep: true,
    };
    match Arc::from_svg_arc(&arc) {
        Some(arc) => arc.to_cubic_beziers(PATH_DATA_ARC_TOLERANCE, |first, second, end| {
            path.curve_to(first, second, end);
        }),
        None => path.line_to(to),
    }
}

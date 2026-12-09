// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::units::Dp;
use std::f64::consts::FRAC_PI_2;

#[derive(Debug, thiserror::Error)]
#[error("valid test geometry could not be constructed")]
struct InvalidGeometry;

type GeometryResult = Result<(), InvalidGeometry>;

fn css_rect(x: f64, y: f64, width: f64, height: f64) -> Result<CssRect, InvalidGeometry> {
    CssRect::new(x, y, width, height).ok_or(InvalidGeometry)
}

fn css_size(width: f64, height: f64) -> Result<CssSize, InvalidGeometry> {
    CssSize::new(width, height).ok_or(InvalidGeometry)
}

fn css_edges(left: f64, right: f64, top: f64, bottom: f64) -> Result<CssEdges, InvalidGeometry> {
    CssEdges::new(left, right, top, bottom).ok_or(InvalidGeometry)
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x: Dp::new(x),
        y: Dp::new(y),
        width: Dp::new(width),
        height: Dp::new(height),
    }
}

#[test]
fn invalid_geometry_cannot_be_constructed() {
    assert_eq!(CssPoint::new(f64::NAN, 0.0), None);
    assert_eq!(CssPoint::new(0.0, f64::INFINITY), None);
    assert_eq!(CssSize::new(-1.0, 10.0), None);
    assert_eq!(CssSize::new(10.0, f64::NAN), None);
    assert_eq!(CssRect::new(0.0, 0.0, -5.0, 100.0), None);
    assert_eq!(CssRect::new(0.0, f64::INFINITY, 10.0, 10.0), None);
    assert_eq!(CssEdges::new(-1.0, 0.0, 0.0, 0.0), None);
    assert_eq!(LinearTransform2d::new(f64::NAN, 0.0, 0.0, 1.0), None);
    assert_eq!(
        LinearTransform2d::scale(0.0, 1.0).and_then(LinearTransform2d::inverse),
        None
    );
    assert_eq!(
        LinearTransform2d::scale(0.0, 1.0)
            .and_then(|singular| FixedContainingBlock::new(CssPoint::ZERO, singular)),
        None
    );
}

#[test]
fn css_transform_properties_parse_into_linear_transforms() -> GeometryResult {
    assert_eq!(
        LinearTransform2d::parse_css_transform("none"),
        Some(LinearTransform2d::IDENTITY)
    );
    assert_eq!(
        LinearTransform2d::parse_css_transform("matrix(2, 0, 0, 0.5, 40, -10)"),
        LinearTransform2d::scale(2.0, 0.5)
    );
    assert_eq!(
        LinearTransform2d::parse_css_transform(
            "matrix3d(2, 0, 0, 0, 0, 3, 0, 0, 0, 0, 1, 0, 10, 20, 0, 1)"
        ),
        LinearTransform2d::scale(2.0, 3.0)
    );
    assert_eq!(
        LinearTransform2d::parse_css_transform(
            "matrix3d(1, 0, 0, 0.001, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)"
        ),
        None
    );
    assert_eq!(
        LinearTransform2d::parse_css_scale("2"),
        LinearTransform2d::scale(2.0, 2.0)
    );
    assert_eq!(
        LinearTransform2d::parse_css_scale("200% 50%"),
        LinearTransform2d::scale(2.0, 0.5)
    );
    let quarter_turn = LinearTransform2d::parse_css_rotate("90deg").ok_or(InvalidGeometry)?;
    let expected = LinearTransform2d::rotate(FRAC_PI_2).ok_or(InvalidGeometry)?;
    assert_eq!(quarter_turn, expected);
    assert_eq!(
        LinearTransform2d::parse_css_rotate("0 0 1 0.25turn"),
        Some(expected)
    );
    assert_eq!(LinearTransform2d::parse_css_rotate("1 0 0 45deg"), None);
    Ok(())
}

#[test]
fn canvas_rect_placement_maps_offscreen_and_transformed_bounds_without_clamping() -> GeometryResult
{
    let scrolled_canvas = AnchorCanvas::new(
        css_rect(100.0, -200.0, 824.0, 624.0)?,
        css_size(824.0, 624.0)?,
        css_edges(12.0, 12.0, 12.0, 12.0)?,
        LinearTransform2d::IDENTITY,
    )
    .ok_or(InvalidGeometry)?;
    assert_eq!(
        place_canvas_rect(
            rect(20.0, 50.0, 80.0, 30.0),
            scrolled_canvas,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(132.0, -138.0, 80.0, 30.0)?)
    );
    assert_eq!(
        place_canvas_rect(
            rect(0.0, 0.0, 0.0, 0.0),
            scrolled_canvas,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(112.0, -188.0, 0.0, 0.0)?)
    );
    assert_eq!(
        place_canvas_rect(
            rect(0.0, 0.0, -1.0, 10.0),
            scrolled_canvas,
            FixedContainingBlock::VIEWPORT,
        ),
        None
    );
    assert_eq!(
        place_canvas_rect(
            rect(f64::NAN, 0.0, 10.0, 10.0),
            scrolled_canvas,
            FixedContainingBlock::VIEWPORT,
        ),
        None
    );

    let ancestor_scale = LinearTransform2d::scale(2.0, 2.0).ok_or(InvalidGeometry)?;
    let origin = CssPoint::new(50.0, 40.0).ok_or(InvalidGeometry)?;
    let block = FixedContainingBlock::new(origin, ancestor_scale).ok_or(InvalidGeometry)?;
    let transformed_canvas = AnchorCanvas::new(
        css_rect(90.0, 100.0, 400.0, 300.0)?,
        css_size(200.0, 150.0)?,
        css_edges(10.0, 10.0, 5.0, 5.0)?,
        ancestor_scale,
    )
    .ok_or(InvalidGeometry)?;
    assert_eq!(
        place_canvas_rect(rect(15.0, 25.0, 40.0, 20.0), transformed_canvas, block),
        Some(css_rect(45.0, 60.0, 40.0, 20.0)?)
    );
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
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

fn unscaled_canvas(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<AnchorCanvas, InvalidGeometry> {
    AnchorCanvas::new(
        css_rect(x, y, width, height)?,
        css_size(width, height)?,
        CssEdges::ZERO,
        LinearTransform2d::IDENTITY,
    )
    .ok_or(InvalidGeometry)
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x: Dp::new(x),
        y: Dp::new(y),
        width: Dp::new(width),
        height: Dp::new(height),
    }
}

fn assert_rect_close(actual: Option<CssRect>, expected: (f64, f64, f64, f64)) {
    let Some(actual) = actual else {
        assert_eq!(
            actual,
            CssRect::new(expected.0, expected.1, expected.2, expected.3)
        );
        return;
    };
    let tolerance = 1e-9;
    assert!(
        (actual.x() - expected.0).abs() <= tolerance,
        "x: {actual:?} vs {expected:?}"
    );
    assert!(
        (actual.y() - expected.1).abs() <= tolerance,
        "y: {actual:?} vs {expected:?}"
    );
    assert!(
        (actual.width() - expected.2).abs() <= tolerance,
        "width: {actual:?} vs {expected:?}"
    );
    assert!(
        (actual.height() - expected.3).abs() <= tolerance,
        "height: {actual:?} vs {expected:?}"
    );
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
fn a_caret_inside_the_canvas_is_placed_relative_to_its_content_box() -> GeometryResult {
    let canvas = unscaled_canvas(100.0, 50.0, 800.0, 600.0)?;
    let viewport = Some(css_size(1024.0, 768.0)?);
    assert_eq!(
        place_input_anchor(
            rect(20.0, 40.0, 2.0, 18.0),
            canvas,
            viewport,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(120.0, 90.0, 2.0, 18.0)?)
    );
    Ok(())
}

#[test]
fn a_zero_sized_caret_still_keeps_a_one_pixel_focusable_box() -> GeometryResult {
    let canvas = unscaled_canvas(10.0, 20.0, 300.0, 200.0)?;
    assert_eq!(
        place_input_anchor(
            rect(5.0, 10.0, 0.0, 0.0),
            canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(15.0, 30.0, 1.0, 1.0)?)
    );
    Ok(())
}

#[test]
fn an_off_canvas_caret_is_clamped_to_the_canvas_content_box() -> GeometryResult {
    let canvas = unscaled_canvas(40.0, 30.0, 200.0, 100.0)?;
    assert_eq!(
        place_input_anchor(
            rect(-25.0, 150.0, 4.0, 20.0),
            canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(40.0, 110.0, 4.0, 20.0)?)
    );
    Ok(())
}

#[test]
fn a_scrolled_canvas_clamps_the_anchor_into_the_viewport() -> GeometryResult {
    let canvas = unscaled_canvas(-100.0, -200.0, 1200.0, 1200.0)?;
    let viewport = Some(css_size(500.0, 400.0)?);
    assert_eq!(
        place_input_anchor(
            rect(20.0, 50.0, 2.0, 16.0),
            canvas,
            viewport,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(0.0, 0.0, 2.0, 16.0)?)
    );
    assert_eq!(
        place_input_anchor(
            rect(900.0, 900.0, 10.0, 24.0),
            canvas,
            viewport,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(490.0, 376.0, 10.0, 24.0)?)
    );
    Ok(())
}

#[test]
fn a_non_finite_caret_produces_no_anchor() -> GeometryResult {
    let canvas = unscaled_canvas(0.0, 0.0, 400.0, 300.0)?;
    assert_eq!(
        place_input_anchor(
            rect(f64::NAN, 0.0, 1.0, 16.0),
            canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        None
    );
    Ok(())
}

#[test]
fn scaled_canvas_maps_chrome_and_caret_with_fractional_precision() -> GeometryResult {
    let transform = LinearTransform2d::scale(2.0, 0.5).ok_or(InvalidGeometry)?;
    let canvas = AnchorCanvas::new(
        css_rect(100.0, 50.0, 1648.0, 312.0)?,
        css_size(824.0, 624.0)?,
        css_edges(12.0, 12.0, 12.0, 12.0)?,
        transform,
    )
    .ok_or(InvalidGeometry)?;
    assert_eq!(
        place_input_anchor(
            rect(20.0, 40.0, 2.0, 18.0),
            canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        Some(css_rect(164.0, 76.0, 4.0, 9.0)?)
    );
    Ok(())
}

#[test]
fn rotated_and_skewed_canvases_place_the_anchor_at_the_transformed_caret() -> GeometryResult {
    let rotated_90 = LinearTransform2d::rotate(FRAC_PI_2).ok_or(InvalidGeometry)?;
    let canvas = AnchorCanvas::new(
        css_rect(100.0, 50.0, 600.0, 800.0)?,
        css_size(800.0, 600.0)?,
        CssEdges::ZERO,
        rotated_90,
    )
    .ok_or(InvalidGeometry)?;
    assert_rect_close(
        place_input_anchor(
            rect(20.0, 40.0, 2.0, 18.0),
            canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        (642.0, 70.0, 18.0, 2.0),
    );

    let skewed = LinearTransform2d::new(1.0, 0.0, 0.5, 1.0).ok_or(InvalidGeometry)?;
    let skewed_canvas = AnchorCanvas::new(
        css_rect(10.0, 20.0, 300.0, 200.0)?,
        css_size(200.0, 200.0)?,
        CssEdges::ZERO,
        skewed,
    )
    .ok_or(InvalidGeometry)?;
    assert_rect_close(
        place_input_anchor(
            rect(20.0, 40.0, 4.0, 10.0),
            skewed_canvas,
            None,
            FixedContainingBlock::VIEWPORT,
        ),
        (50.0, 60.0, 9.0, 10.0),
    );
    Ok(())
}

#[test]
fn transformed_ancestor_places_fixed_anchor_relative_to_its_containing_block() -> GeometryResult {
    let translated_origin = CssPoint::new(50.0, 30.0).ok_or(InvalidGeometry)?;
    let translated_block =
        FixedContainingBlock::new(translated_origin, LinearTransform2d::IDENTITY)
            .ok_or(InvalidGeometry)?;
    let canvas = unscaled_canvas(100.0, 80.0, 400.0, 300.0)?;
    assert_eq!(
        place_input_anchor(rect(20.0, 10.0, 2.0, 16.0), canvas, None, translated_block),
        Some(css_rect(70.0, 60.0, 2.0, 16.0)?)
    );

    let ancestor_scale = LinearTransform2d::scale(2.0, 2.0).ok_or(InvalidGeometry)?;
    let scaled_block =
        FixedContainingBlock::new(translated_origin, ancestor_scale).ok_or(InvalidGeometry)?;
    let scaled_canvas = AnchorCanvas::new(
        css_rect(70.0, 70.0, 1648.0, 1248.0)?,
        css_size(824.0, 624.0)?,
        css_edges(12.0, 12.0, 12.0, 12.0)?,
        ancestor_scale,
    )
    .ok_or(InvalidGeometry)?;
    assert_eq!(
        place_input_anchor(
            rect(20.0, 40.0, 2.0, 18.0),
            scaled_canvas,
            None,
            scaled_block,
        ),
        Some(css_rect(42.0, 72.0, 2.0, 18.0)?)
    );
    Ok(())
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

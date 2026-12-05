// SPDX-License-Identifier: GPL-3.0-only
use super::{ConvertError, convert};
use crate::outline::{GridSize, Outline, Segment};
use kurbo::Point;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("cannot convert the icon")]
    Convert(#[from] ConvertError),
    #[error("the icon has {0} paths")]
    PathCount(usize),
    #[error("a segment of the curve is no cubic curve")]
    NotCubic,
}

fn lucide(shapes: &str) -> String {
    let root = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" "#,
        r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" "#,
        r#"stroke-linejoin="round">"#,
    );
    format!("{root}{shapes}</svg>")
}

fn only_outline(shapes: &str) -> Result<Outline, TestError> {
    let mut icon = convert(&lucide(shapes))?;
    match icon.paths.pop() {
        Some(outline) if icon.paths.is_empty() => Ok(outline),
        _ => Err(TestError::PathCount(icon.paths.len() + 1)),
    }
}

fn stroked(start: (f64, f64), segments: Vec<Segment>, closed: bool) -> Outline {
    Outline {
        start: start.into(),
        segments,
        closed,
        stroke: Some(2.0),
    }
}

fn line(x: f64, y: f64) -> Segment {
    Segment::Line(Point::new(x, y))
}

fn cubic_ends(outline: &Outline) -> Result<Vec<Point>, TestError> {
    (outline.segments.iter())
        .map(|segment| match segment {
            Segment::Cubic { to, .. } => Ok(*to),
            Segment::Line(_) | Segment::Quadratic { .. } => Err(TestError::NotCubic),
        })
        .collect()
}

fn error_of(svg: &str) -> Option<ConvertError> {
    convert(svg).err()
}

#[test]
fn a_line_keeps_its_points_and_a_circle_stays_closed_curves_on_its_circle() -> Result<(), TestError>
{
    let icon = convert(&lucide(
        r#"<path d="m21 21-4.34-4.34" /><circle cx="11" cy="11" r="8" />"#,
    ))?;
    assert_eq!(
        icon.grid,
        GridSize {
            width: 24.0,
            height: 24.0
        }
    );
    let [line_path, ring] = icon.paths.as_slice() else {
        return Err(TestError::PathCount(icon.paths.len()));
    };
    let end = 21.0 - 4.34;
    assert_eq!(
        *line_path,
        stroked((21.0, 21.0), vec![line(end, end)], false)
    );
    assert!(ring.closed && ring.stroke == Some(2.0));
    assert_eq!(ring.start, Point::new(19.0, 11.0));
    let center = Point::new(11.0, 11.0);
    for to in cubic_ends(ring)? {
        assert!((to.distance(center) - 8.0).abs() < 1e-12, "{to:?}");
    }
    Ok(())
}

#[test]
fn a_filled_and_stroked_shape_gives_its_closed_fill_before_its_stroke() -> Result<(), ConvertError>
{
    let icon = convert(&lucide(r#"<path d="M4 4h6v6" fill="currentColor" />"#))?;
    let corner = vec![line(10.0, 4.0), line(10.0, 10.0)];
    assert_eq!(
        icon.paths,
        [
            Outline {
                start: Point::new(4.0, 4.0),
                segments: corner.clone(),
                closed: true,
                stroke: None,
            },
            stroked((4.0, 4.0), corner, false),
        ]
    );
    Ok(())
}

#[test]
fn a_file_that_cannot_be_drawn_as_solid_paths_is_an_error() {
    assert!(matches!(error_of("<svg"), Some(ConvertError::ParseXml(_))));
    assert!(matches!(
        error_of(&lucide(
            r#"<g transform="scale(2)"><path d="M2 2h4" /></g>"#
        )),
        Some(ConvertError::Transformed)
    ));
    for paint in [
        r#"stroke-opacity="0.5""#,
        r#"fill="url(#g)""#,
        r#"stroke="rgba(0, 0, 0, 0.5)""#,
        r#"stroke="context-stroke""#,
    ] {
        let gradient = concat!(
            r#"<linearGradient id="g"><stop offset="0" stop-color="red" />"#,
            r#"<stop offset="1" stop-color="blue" /></linearGradient>"#,
        );
        let svg = lucide(&format!(r#"{gradient}<path d="M2 2h4v4" {paint} />"#));
        assert!(
            matches!(error_of(&svg), Some(ConvertError::Paint)),
            "{paint}"
        );
    }
    for stroke in [
        r#"stroke-linecap="butt""#,
        r#"stroke-linejoin="miter""#,
        r#"stroke-dasharray="2 2""#,
    ] {
        let svg = lucide(&format!(r#"<path d="M2 2h4v4" {stroke} />"#));
        assert!(
            matches!(error_of(&svg), Some(ConvertError::StrokeStyle)),
            "{stroke}"
        );
    }
    for effect in [
        r#"opacity="0.5""#,
        r#"mix-blend-mode="multiply""#,
        r#"isolation="isolate""#,
        r#"clip-path="url(#c)""#,
        r#"mask="url(#m)""#,
        r#"filter="url(#f)""#,
    ] {
        let group = lucide(&format!(
            r#"<g {effect}><path d="M2 2h4" /><path d="M2 4h4" /></g>"#
        ));
        assert!(
            matches!(error_of(&group), Some(ConvertError::GroupEffect)),
            "{effect}"
        );
    }
    assert!(matches!(error_of(&lucide("")), Some(ConvertError::Empty)));
}

#[test]
fn images_text_and_unread_attributes_are_errors_instead_of_being_left_out() {
    for element in [
        r#"<image href="icon.png" width="4" height="4" />"#,
        "<text>A</text>",
        "<use href=\"#a\" />",
        r#"<svg><path d="M2 2h4" /></svg>"#,
    ] {
        assert!(
            matches!(
                error_of(&lucide(element)),
                Some(ConvertError::Unsupported { .. })
            ),
            "{element}"
        );
    }
    for attribute in [
        r#"<path d="M2 2h4" fill-rule="evenodd" />"#,
        r#"<path d="M2 2h4" style="stroke: red" />"#,
        r#"<circle cx="4" cy="4" r="2" d="M2 2h4" />"#,
    ] {
        assert!(
            matches!(
                error_of(&lucide(attribute)),
                Some(ConvertError::UnsupportedAttribute { .. })
            ),
            "{attribute}"
        );
    }
    assert!(matches!(
        error_of(&lucide(r#"<circle cx="4" cy="4" r="2mm" />"#)),
        Some(ConvertError::Unit { .. })
    ));
    assert!(matches!(
        error_of(&lucide(r#"<path d="M2 2h" />"#)),
        Some(ConvertError::ParseAttribute { .. })
    ));
}

#[test]
fn a_file_without_an_untransformed_grid_is_an_error() {
    let unnamespaced = r#"<svg width="24" height="24"><path d="M2 2h4" /></svg>"#;
    assert!(matches!(error_of(unnamespaced), Some(ConvertError::NotSvg)));
    let sizeless = r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M2 2h4" /></svg>"#;
    assert!(matches!(error_of(sizeless), Some(ConvertError::Size)));
    let scaled = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24">"#,
        r#"<path d="M2 2h4" stroke="black" stroke-linecap="round" stroke-linejoin="round" />"#,
        "</svg>",
    );
    assert!(matches!(error_of(scaled), Some(ConvertError::Transformed)));
}

#[test]
fn the_view_box_gives_the_grid_when_the_size_is_missing() -> Result<(), ConvertError> {
    let svg = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 12">"#,
        r#"<path d="M2 2h4v4z" /></svg>"#,
    );
    let icon = convert(svg)?;
    assert_eq!(
        icon.grid,
        GridSize {
            width: 16.0,
            height: 12.0
        }
    );
    assert_eq!(
        icon.paths,
        [Outline {
            start: Point::new(2.0, 2.0),
            segments: vec![line(6.0, 2.0), line(6.0, 6.0)],
            closed: true,
            stroke: None,
        }]
    );
    Ok(())
}

#[test]
fn an_open_path_that_returns_to_its_start_is_closed_and_keeps_its_last_curve()
-> Result<(), TestError> {
    let heart = only_outline(
        r#"<path d="M2 9.5c0-3 4-6 10-1c6-5 10-2 10 1c0 4-6 8-10 11c-4-3-10-7-10-11" />"#,
    )?;
    assert!(heart.closed && heart.stroke == Some(2.0));
    assert_eq!(heart.start, Point::new(2.0, 9.5));
    assert_eq!(heart.segments.len(), 4);
    assert!(matches!(
        heart.segments.last(),
        Some(Segment::Cubic { to, .. }) if *to == Point::new(2.0, 9.5)
    ));
    Ok(())
}

#[test]
fn a_relative_path_that_returns_to_its_start_up_to_rounding_is_closed() -> Result<(), TestError> {
    let petal = only_outline(
        r#"<path d="M4.5 17c2.8-.5 4.4 0 5.5.8s1.8 2.2 2.3 3.7c-2 .4-3.5.4-4.8-.3-1.2-.6-2.3-1.9-3-4.2" />"#,
    )?;
    let end = cubic_ends(&petal)?.last().copied();
    assert!(end.is_some_and(|end| end != petal.start && end.distance(petal.start) < 1e-12));
    assert!(petal.closed);
    let open = only_outline(
        r#"<path d="M4.5 17c2.8-.5 4.4 0 5.5.8s1.8 2.2 2.3 3.7c-2 .4-3.5.4-4.8-.3" />"#,
    )?;
    assert!(!open.closed);
    Ok(())
}

#[test]
fn a_line_that_returns_to_the_start_is_the_closing_line() -> Result<(), TestError> {
    let triangle = only_outline(r#"<path d="M2 2h4v4L2 2" />"#)?;
    assert!(triangle.closed);
    assert_eq!(triangle.segments, [line(6.0, 2.0), line(6.0, 6.0)]);
    Ok(())
}

#[test]
fn lines_polylines_and_polygons_keep_their_points() -> Result<(), TestError> {
    assert_eq!(
        only_outline(r#"<line x1="2" y1="3" x2="20" y2="21" />"#)?,
        stroked((2.0, 3.0), vec![line(20.0, 21.0)], false)
    );
    assert_eq!(
        only_outline(r#"<polyline points="22 12 16 12 14 15" />"#)?,
        stroked(
            (22.0, 12.0),
            vec![line(16.0, 12.0), line(14.0, 15.0)],
            false
        )
    );
    assert_eq!(
        only_outline(r#"<polygon points="12,2 19,21 5,21" />"#)?,
        stroked((12.0, 2.0), vec![line(19.0, 21.0), line(5.0, 21.0)], true)
    );
    Ok(())
}

#[test]
fn a_sharp_rect_is_its_closed_corners() -> Result<(), TestError> {
    assert_eq!(
        only_outline(r#"<rect x="3" y="4" width="18" height="14" />"#)?,
        stroked(
            (3.0, 4.0),
            vec![line(21.0, 4.0), line(21.0, 18.0), line(3.0, 18.0)],
            true
        )
    );
    Ok(())
}

#[test]
fn a_rounded_rect_turns_each_corner_on_its_radii() -> Result<(), TestError> {
    let rect = only_outline(r#"<rect x="2" y="4" width="20" height="16" rx="2" ry="3" />"#)?;
    assert!(rect.closed);
    assert_eq!(rect.start, Point::new(4.0, 4.0));
    let corners: Vec<Point> = (rect.segments.iter())
        .filter(|segment| matches!(segment, Segment::Line(_)))
        .map(|segment| segment.end())
        .collect();
    assert_eq!(
        corners,
        [
            Point::new(20.0, 4.0),
            Point::new(22.0, 17.0),
            Point::new(4.0, 20.0),
            Point::new(2.0, 7.0),
        ]
    );
    assert!(matches!(
        rect.segments.last(),
        Some(Segment::Cubic { to, .. }) if to.distance(rect.start) < 1e-12
    ));
    Ok(())
}

#[test]
fn a_radius_beyond_half_the_rect_is_clamped() -> Result<(), TestError> {
    let clamped = only_outline(r#"<rect x="0" y="0" width="4" height="8" rx="10" />"#)?;
    let expected = only_outline(r#"<rect x="0" y="0" width="4" height="8" rx="2" ry="4" />"#)?;
    assert_eq!(clamped, expected);
    Ok(())
}

#[test]
fn an_ellipse_is_closed_curves_through_its_four_extremes() -> Result<(), TestError> {
    let ellipse = only_outline(r#"<ellipse cx="12" cy="5" rx="9" ry="3" />"#)?;
    assert!(ellipse.closed);
    assert_eq!(ellipse.start, Point::new(21.0, 5.0));
    let ends = cubic_ends(&ellipse)?;
    for extreme in [(12.0, 8.0), (3.0, 5.0), (12.0, 2.0), (21.0, 5.0)] {
        let extreme = Point::from(extreme);
        assert!(
            ends.iter().any(|end| end.distance(extreme) < 1e-12),
            "{extreme:?}"
        );
    }
    for to in ends {
        let (x, y) = ((to.x - 12.0) / 9.0, (to.y - 5.0) / 3.0);
        assert!((x.hypot(y) - 1.0).abs() < 1e-12, "{to:?}");
    }
    Ok(())
}

#[test]
fn shapes_without_extent_and_definitions_draw_nothing() {
    for shape in [
        r#"<circle cx="4" cy="4" r="0" />"#,
        r#"<ellipse cx="4" cy="4" rx="2" ry="0" />"#,
        r#"<rect x="2" y="2" width="0" height="4" />"#,
        r#"<polyline points="2 2" />"#,
        r#"<path d="M2 2" />"#,
        r#"<path d="M2 2h4" stroke="none" />"#,
        r#"<path d="M2 2h4" stroke-width="0" />"#,
        r#"<defs><path id="a" d="M2 2h4" /></defs>"#,
        "<title>Empty</title>",
    ] {
        assert!(
            matches!(error_of(&lucide(shape)), Some(ConvertError::Empty)),
            "{shape}"
        );
    }
}

#[test]
fn groups_pass_their_paint_and_identity_transforms_to_their_shapes() -> Result<(), TestError> {
    let outline = only_outline(concat!(
        r#"<g stroke-width="3" transform="translate(2 1)">"#,
        r#"<g transform="translate(-2 -1)" stroke-opacity="1">"#,
        r#"<path d="M2 2h4" stroke-width="inherit" /></g></g>"#,
    ))?;
    assert_eq!(
        outline,
        Outline {
            stroke: Some(3.0),
            ..stroked((2.0, 2.0), vec![line(6.0, 2.0)], false)
        }
    );
    let transformed_unpainted = lucide(r#"<path d="M2 2h4" transform="scale(2)" stroke="none" />"#);
    assert!(matches!(
        error_of(&transformed_unpainted),
        Some(ConvertError::Empty)
    ));
    Ok(())
}

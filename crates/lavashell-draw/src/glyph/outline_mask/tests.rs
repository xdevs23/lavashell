// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::VectorPoint;
use crate::path::{PathCommand, PathContour};

fn rectangle(left: f64, top: f64, right: f64, bottom: f64) -> Result<PathData, DrawError> {
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)]
        .map(|(x, y)| VectorPoint::new(x, y));
    let [first, second, third, fourth] = corners;
    Ok(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(first?),
        PathCommand::LineTo(second?),
        PathCommand::LineTo(third?),
        PathCommand::LineTo(fourth?),
        PathCommand::Close,
    ])]))
}

#[test]
fn an_outline_on_whole_pixels_covers_its_pixels_fully_where_it_lies() -> Result<(), DrawError> {
    let mask = GlyphMask::of_outline(
        &rectangle(1.0, -2.0, 3.0, 0.0)?,
        FillRule::NonZero,
        GlyphMaskKind::Grayscale,
    )?;
    let expected = GlyphMask::new(
        1,
        -2,
        PixelExtent::new(2, 2)?,
        GlyphMaskPixels::R8(vec![255; 4]),
    )?;
    assert_eq!(mask, Some(expected));
    Ok(())
}

#[test]
fn an_outline_between_pixels_covers_each_pixel_by_its_area_in_it() -> Result<(), DrawError> {
    let mask = GlyphMask::of_outline(
        &rectangle(0.5, 0.0, 2.5, 1.0)?,
        FillRule::NonZero,
        GlyphMaskKind::Grayscale,
    )?;
    let expected = GlyphMask::new(
        0,
        0,
        PixelExtent::new(3, 1)?,
        GlyphMaskPixels::R8(vec![128, 255, 128]),
    )?;
    assert_eq!(mask, Some(expected));
    Ok(())
}

#[test]
fn a_subpixel_mask_covers_each_third_of_a_pixel_in_its_own_channel() -> Result<(), DrawError> {
    let outline = rectangle(0.0, 0.0, 1.0 / 3.0, 1.0)?;
    for (kind, pixel) in [
        (GlyphMaskKind::SubpixelRgb, [255, 0, 0, 85]),
        (GlyphMaskKind::SubpixelBgr, [0, 0, 255, 85]),
    ] {
        let mask = GlyphMask::of_outline(&outline, FillRule::NonZero, kind)?;
        let expected = GlyphMask::new(
            0,
            0,
            PixelExtent::new(1, 1)?,
            GlyphMaskPixels::Rgba8(vec![pixel]),
        )?;
        assert_eq!(mask, Some(expected), "{kind:?}");
    }
    Ok(())
}

#[test]
fn an_empty_outline_has_no_mask() -> Result<(), DrawError> {
    let mask = GlyphMask::of_outline(
        &PathData::default(),
        FillRule::NonZero,
        GlyphMaskKind::Grayscale,
    )?;
    assert_eq!(mask, None);
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{AffineTransform, CornerRadii, CornerRadius, PixelRect, RoundedRect};

fn fill_of(radii: CornerRadii, transform: AffineTransform) -> Result<OutlineFill, GpuDrawError> {
    let rect = PixelRect::from_edges(10.25, 20.5, 130.75, 96.125)?;
    let shape = RoundedRectShape::new(RoundedRect::new(rect, radii), transform)?;
    Ok(OutlineRecords::of(&shape)?.fill())
}

fn sharp() -> Result<CornerRadii, DrawError> {
    CornerRadii::uniform(0.0)
}

#[test]
fn a_sharp_rect_under_a_scale_and_a_translation_fills_its_bounds_as_a_sharp_rect()
-> Result<(), GpuDrawError> {
    let placed =
        AffineTransform::translation(7.5, -3.25)?.concat(AffineTransform::scale(1.5, -2.0)?)?;
    for transform in [AffineTransform::IDENTITY, placed] {
        assert_eq!(fill_of(sharp()?, transform)?, OutlineFill::Sharp);
    }
    Ok(())
}

#[test]
fn a_rect_with_one_rounded_corner_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    let zero = CornerRadius::elliptical(0.0, 0.0)?;
    let radii = CornerRadii::new(zero, zero, CornerRadius::elliptical(4.0, 2.0)?, zero);
    assert_eq!(
        fill_of(radii, AffineTransform::IDENTITY)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_rotated_sharp_rect_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    assert_eq!(
        fill_of(sharp()?, AffineTransform::rotation(0.3)?)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_single_band_short_of_the_bounds_keeps_the_rounded_outline() {
    let records = OutlineRecords {
        header: CountedRecordHeader {
            bounds: [0.0, 0.0, 8.0, 8.0],
            count: [0, 1, 0, 0],
        },
        pieces: Vec::new(),
        bands: vec![[0.0, 0.5, 8.0, 8.0]],
    };
    assert_eq!(records.fill(), OutlineFill::Rounded);
}

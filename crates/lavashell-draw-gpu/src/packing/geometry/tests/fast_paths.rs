// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn analytical_gradient_under_curved_clip_routes_to_rect_gradients_and_clipped_gradients()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let outer_clip = RoundedRect::new(card_rect, CornerRadii::uniform(4.0)?);
    let mid = UnitInterval::new(0.5)?;
    let red = WorkingColor::from_srgb_u8(250, 90, 40, 255);
    let blue = WorkingColor::from_srgb_u8(40, 120, 240, 255);
    let hard_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, red),
        vec![
            GradientStop::new(mid, red),
            GradientStop::new(mid, blue),
            GradientStop::new(UnitInterval::ONE, blue),
        ],
    )?;
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(512.0, 512.0)?,
        },
        hard_stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let clipped = pack_specialized(512, |leaf| {
        leaf.clipped(outer_clip, |inside| {
            inside.fill_rounded_rect(card, paint);
        });
        Ok(())
    })?;
    assert_eq!(
        clipped.groups(),
        [
            MenuGroup::RectGradients.group(),
            MenuGroup::ClippedGradients.group(),
        ]
    );
    Ok(())
}

#[test]
fn integer_and_split_interior_rects_set_the_full_pixel_shape_flag() -> Result<(), GpuDrawError> {
    let integer = RoundedRect::sharp(PixelRect::from_edges(10.0, 20.0, 90.0, 80.0)?);
    let fractional = RoundedRect::sharp(PixelRect::from_edges(10.5, 20.0, 90.0, 80.0)?);
    let paint = Paint::solid(WorkingColor::from_srgb_u8(80, 140, 220, 255));
    let packed_integer = pack_specialized(128, |leaf| {
        leaf.fill_rounded_rect(integer, paint.clone());
        Ok(())
    })?;
    assert_eq!(packed_integer.runs.len(), 1);
    assert_eq!(packed_integer.runs[0].1[0].shape[0], ShapeKind::Rect.code());
    assert_eq!(packed_integer.runs[0].1[0].shape[2], 1);

    let packed_fractional = pack_specialized(128, |leaf| {
        leaf.fill_rounded_rect(fractional, paint.clone());
        Ok(())
    })?;
    assert_eq!(packed_fractional.runs.len(), 1);
    assert_eq!(
        packed_fractional.runs[0].1[0].shape[0],
        ShapeKind::Rect.code()
    );
    assert_eq!(packed_fractional.runs[0].1[0].shape[2], 0);

    let card_rect = PixelRect::from_edges(16.0, 16.0, 112.0, 96.0)?;
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(12.0)?);
    let outer_clip = RoundedRect::new(card_rect, CornerRadii::uniform(4.0)?);
    let clipped = pack_specialized(128, |leaf| {
        leaf.clipped(outer_clip, |inside| {
            inside.fill_rounded_rect(card, paint);
        });
        Ok(())
    })?;
    assert_eq!(clipped.runs[0].1[0].shape[0], ShapeKind::Rect.code());
    assert_eq!(clipped.runs[0].1[0].shape[2], 1);
    Ok(())
}

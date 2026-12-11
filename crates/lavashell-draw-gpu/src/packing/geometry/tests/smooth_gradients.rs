// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn pixel_outside_uniform_rrect(pixel: PixelRect, bounds: PixelRect, radius: f64) -> bool {
    let cx0 = pixel.min_x().max(bounds.min_x());
    let cy0 = pixel.min_y().max(bounds.min_y());
    let cx1 = pixel.max_x().min(bounds.max_x());
    let cy1 = pixel.max_y().min(bounds.max_y());
    if cx0 >= cx1 || cy0 >= cy1 {
        return true;
    }
    let corners = [
        (
            cx1 <= bounds.min_x() + radius && cy1 <= bounds.min_y() + radius,
            bounds.min_x() + radius - cx1,
            bounds.min_y() + radius - cy1,
        ),
        (
            cx0 >= bounds.max_x() - radius && cy1 <= bounds.min_y() + radius,
            cx0 - (bounds.max_x() - radius),
            bounds.min_y() + radius - cy1,
        ),
        (
            cx0 >= bounds.max_x() - radius && cy0 >= bounds.max_y() - radius,
            cx0 - (bounds.max_x() - radius),
            cy0 - (bounds.max_y() - radius),
        ),
        (
            cx1 <= bounds.min_x() + radius && cy0 >= bounds.max_y() - radius,
            bounds.min_x() + radius - cx1,
            cy0 - (bounds.max_y() - radius),
        ),
    ];
    corners
        .into_iter()
        .any(|(in_box, dx, dy)| in_box && dx.hypot(dy) >= radius)
}

fn assert_orb_pixels_exact(orb_rects: &[PixelRect], orb_rect: PixelRect) -> Result<(), DrawError> {
    let mut covered_pixels = 0_u32;
    let mut culled_pixels = 0_u32;
    for row in 20_u32..180_u32 {
        let y = f64::from(row);
        for col in 260_u32..420_u32 {
            let x = f64::from(col);
            let pixel = PixelRect::from_edges(x, y, x + 1.0, y + 1.0)?;
            let covered = orb_rects
                .iter()
                .filter(|&&rect| rect.overlaps(pixel))
                .count();
            if covered == 0 {
                assert!(pixel_outside_uniform_rrect(pixel, orb_rect, 80.0));
                culled_pixels += 1;
            } else {
                assert_eq!(covered, 1);
                covered_pixels += 1;
            }
        }
    }
    assert!(culled_pixels > 0);
    let orb_covered: f64 = orb_rects.iter().copied().map(rect_area).sum();
    assert_eq!(orb_covered, f64::from(covered_pixels));
    assert_eq!(orb_covered + f64::from(culled_pixels), rect_area(orb_rect));
    Ok(())
}

fn assert_clipped_card_pixels_exact(
    rects: &[PixelRect],
    card_rect: PixelRect,
    card_radius: f64,
    clip_radius: f64,
) -> Result<(), DrawError> {
    let mut covered_pixels = 0_u32;
    let mut culled_pixels = 0_u32;
    for row in 20_u32..140_u32 {
        let y = f64::from(row);
        for col in 20_u32..220_u32 {
            let x = f64::from(col);
            let pixel = PixelRect::from_edges(x, y, x + 1.0, y + 1.0)?;
            let covered = rects.iter().filter(|&&rect| rect.overlaps(pixel)).count();
            if covered == 0 {
                assert!(
                    pixel_outside_uniform_rrect(pixel, card_rect, card_radius)
                        || pixel_outside_uniform_rrect(pixel, card_rect, clip_radius)
                );
                culled_pixels += 1;
            } else {
                assert_eq!(covered, 1);
                covered_pixels += 1;
            }
        }
    }
    let total_area: f64 = rects.iter().copied().map(rect_area).sum();
    assert_eq!(total_area, f64::from(covered_pixels));
    assert_eq!(total_area + f64::from(culled_pixels), rect_area(card_rect));
    Ok(())
}

#[test]
fn smooth_gradient_rounded_rect_and_circle_route_to_rects_and_axis_rounded_and_clipped_splits_interior()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let orb_rect = PixelRect::from_edges(260.0, 20.0, 420.0, 180.0)?;
    let orb = RoundedRect::new(orb_rect, CornerRadii::uniform(80.0)?);
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 90, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(512.0, 512.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(card, paint.clone());
        leaf.fill_rounded_rect(orb, paint.clone());
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );
    let card_bounds = [20.0_f32, 20.0, 220.0, 140.0].map(f32::to_bits);
    let orb_bounds = [260.0_f32, 20.0, 420.0, 180.0].map(f32::to_bits);
    let mut card_rects = Vec::new();
    let mut orb_rects = Vec::new();
    assert_ne!(packed.runs[0].1.len(), 0);
    assert_ne!(packed.runs[1].1.len(), 0);
    for (run_index, (_group, instances)) in packed.runs.iter().enumerate() {
        for instance in instances {
            if run_index == 0 {
                assert_eq!(instance.shape[0], ShapeKind::Rect.code());
                assert_eq!(instance.shape[2], 1);
            } else {
                assert_eq!(instance.shape[0], ShapeKind::AxisRoundedRect.code());
            }
            assert_eq!(instance.paint[0], BrushKind::Ramp.code());
            let bounds = packed
                .word_at(instance.shape[1])
                .map(|word| bytemuck::cast::<Words, [f32; 4]>(word).map(f32::to_bits));
            let rect = quad_rect(instance.quad)?;
            if bounds == Some(card_bounds) {
                card_rects.push(rect);
            } else {
                assert_eq!(bounds, Some(orb_bounds));
                orb_rects.push(rect);
            }
        }
    }
    assert_pairwise_disjoint(&card_rects);
    assert_pairwise_disjoint(&orb_rects);
    let card_covered: f64 = card_rects.iter().copied().map(rect_area).sum();
    assert_eq!(card_covered, rect_area(card_rect));
    assert_orb_pixels_exact(&orb_rects, orb_rect)?;
    assert_clipped_smooth_gradient_card(card, card_rect, paint)
}

fn assert_clipped_smooth_gradient_card(
    card: RoundedRect,
    card_rect: PixelRect,
    paint: Paint,
) -> Result<(), GpuDrawError> {
    let smaller_clip = RoundedRect::new(card_rect, CornerRadii::uniform(4.0)?);
    let promoted = pack_specialized(512, |leaf| {
        leaf.clipped(smaller_clip, |inside| {
            inside.fill_rounded_rect(card, paint.clone());
        });
        Ok(())
    })?;
    assert_eq!(
        promoted.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );
    let promoted_rects: Vec<PixelRect> = promoted
        .runs
        .iter()
        .flat_map(|(_, instances)| instances.iter())
        .map(|instance| quad_rect(instance.quad))
        .collect::<Result<_, _>>()?;
    assert_pairwise_disjoint(&promoted_rects);
    assert_clipped_card_pixels_exact(&promoted_rects, card_rect, 16.0, 4.0)?;

    let outer_clip = RoundedRect::new(card_rect, CornerRadii::uniform(24.0)?);
    let clipped = pack_specialized(512, |leaf| {
        leaf.clipped(outer_clip, |inside| {
            inside.fill_rounded_rect(card, paint);
        });
        Ok(())
    })?;
    assert_eq!(
        clipped.groups(),
        [
            MenuGroup::Rects.group(),
            MenuGroup::AxisRounded.group(),
            MenuGroup::Clipped.group(),
        ]
    );
    assert!(
        clipped.runs[0]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::Rect.code() && instance.shape[2] == 1)
    );
    assert!(
        clipped.runs[1]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::AxisRoundedRect.code())
    );
    assert!(
        clipped.runs[2]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::RoundedRect.code())
    );
    let clipped_rects: Vec<PixelRect> = clipped
        .runs
        .iter()
        .flat_map(|(_, instances)| instances.iter())
        .map(|instance| quad_rect(instance.quad))
        .collect::<Result<_, _>>()?;
    assert_pairwise_disjoint(&clipped_rects);
    assert_clipped_card_pixels_exact(&clipped_rects, card_rect, 16.0, 24.0)?;
    Ok(())
}

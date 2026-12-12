// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{BlendMode, PositiveScalar};

fn radial_paint(
    center: [f64; 2],
    radius: f64,
    stops: GradientStops,
    extend: GradientExtend,
) -> Result<Paint, DrawError> {
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(center[0], center[1])?,
            radius: PositiveScalar::new(radius)?,
        },
        stops,
        extend,
        InterpolationSpace::Srgb,
    )?)))
}

#[test]
fn smooth_zero_edge_radial_circle_decomposes_into_full_cover_rects_only() -> Result<(), GpuDrawError>
{
    let radius = 770.0;
    let center = [800.0, 800.0];
    let orb = RoundedRect::new(
        PixelRect::from_edges(
            center[0] - radius,
            center[1] - radius,
            center[0] + radius,
            center[1] + radius,
        )?,
        CornerRadii::uniform(radius)?,
    );
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(90, 140, 255, 102),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(90, 140, 255, 0),
        )],
    )?;
    let paint = radial_paint(center, radius, stops, GradientExtend::Clamp)?;
    let packed = pack_specialized(1600, |leaf| {
        leaf.fill_rounded_rect(orb, paint);
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert_eq!(packed.runs.len(), 1);
    let instances = &packed.runs[0].1;
    assert!(
        (5..=13).contains(&instances.len()),
        "expected 5..=13 FullCover rects, got {}",
        instances.len()
    );
    let mut rects = Vec::with_capacity(instances.len());
    for instance in instances {
        assert_eq!(instance.shape[0], ShapeKind::Rect.code());
        assert_eq!(instance.shape[2], 1);
        assert_eq!(instance.paint[0], BrushKind::Ramp.code());
        rects.push(quad_rect(instance.quad)?);
    }
    assert_pairwise_disjoint(&rects);
    let covered: f64 = rects.iter().copied().map(rect_area).sum();
    let disk_area = std::f64::consts::PI * radius * radius;
    assert!(
        covered >= disk_area && covered < disk_area * 1.12,
        "covered={covered}, disk={disk_area}"
    );
    Ok(())
}

fn circle_rect(center: [f64; 2], radius: f64) -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::new(
        PixelRect::from_edges(
            center[0] - radius,
            center[1] - radius,
            center[0] + radius,
            center[1] + radius,
        )?,
        CornerRadii::uniform(radius)?,
    ))
}

#[test]
fn sharp_edge_radial_circles_keep_axis_rounded_rims() -> Result<(), GpuDrawError> {
    let center = [256.0, 256.0];
    let small_radius = 60.0;
    let steep_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 50, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(240, 80, 50, 0),
        )],
    )?;
    let steep_paint = radial_paint(center, small_radius, steep_stops, GradientExtend::Clamp)?;
    let steep_packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(circle_rect(center, small_radius)?, steep_paint);
        Ok(())
    })?;
    assert_eq!(
        steep_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let radius = 240.0;
    let sharp_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 50, 255),
        ),
        vec![
            GradientStop::new(
                UnitInterval::new(0.95)?,
                WorkingColor::from_srgb_u8(240, 80, 50, 255),
            ),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(240, 80, 50, 0),
            ),
        ],
    )?;
    let sharp_paint = radial_paint(center, radius, sharp_stops, GradientExtend::Clamp)?;
    let sharp_packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(circle_rect(center, radius)?, sharp_paint);
        Ok(())
    })?;
    assert_eq!(
        sharp_packed.groups(),
        [
            MenuGroup::RectGradients.group(),
            MenuGroup::Gradients.group()
        ]
    );
    Ok(())
}

#[test]
fn nonzero_edge_and_src_blend_radial_circles_keep_axis_rounded_rims() -> Result<(), GpuDrawError> {
    let radius = 240.0;
    let center = [256.0, 256.0];
    let circle = circle_rect(center, radius)?;
    let nonzero_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 50, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 128),
        )],
    )?;
    let nonzero_paint = radial_paint(center, radius, nonzero_stops, GradientExtend::Clamp)?;
    let nonzero_packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(circle, nonzero_paint);
        Ok(())
    })?;
    assert_eq!(
        nonzero_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let smooth_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(90, 140, 255, 80),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(90, 140, 255, 0),
        )],
    )?;
    let src_blend = radial_paint(center, radius, smooth_stops, GradientExtend::Clamp)?
        .with_blend(BlendMode::Src);
    let src_packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(circle, src_blend);
        Ok(())
    })?;
    assert_eq!(
        src_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );
    Ok(())
}

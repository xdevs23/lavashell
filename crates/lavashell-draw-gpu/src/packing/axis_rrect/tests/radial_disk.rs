// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::WorkingSpace;
use crate::packing::test_support::{NoExternalImages, SurfacePacker, pack_specialized_in_space};
use lavashell_draw::{
    BlendMode, FramePlanner, FrameSession, Group, OutputColorSpace, PixelExtent, PositiveScalar,
    RetainedLeaf,
};
use lavashell_draw_shaders::Partition;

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

fn fade_stops(rgba: [u8; 4]) -> Result<GradientStops, DrawError> {
    GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(rgba[0], rgba[1], rgba[2], rgba[3]),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(rgba[0], rgba[1], rgba[2], 0),
        )],
    )
}

#[test]
fn smooth_zero_edge_radial_circle_decomposes_into_full_cover_rects_only() -> Result<(), GpuDrawError>
{
    let radius = 770.0;
    let center = [800.0, 800.0];
    let orb = circle_rect(center, radius)?;
    let paint = radial_paint(
        center,
        radius,
        fade_stops([90, 140, 255, 102])?,
        GradientExtend::Clamp,
    )?;
    let packed = pack_specialized_in_space(1600, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(orb, paint);
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert_eq!(packed.runs.len(), 1);
    let instances = &packed.runs[0].1;
    assert!(
        (5..=15).contains(&instances.len()),
        "expected 5..=15 FullCover rects, got {}",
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

#[test]
fn sharp_edge_radial_circles_keep_axis_rounded_rims() -> Result<(), GpuDrawError> {
    let center = [256.0, 256.0];
    let small_radius = 60.0;
    let steep_paint = radial_paint(
        center,
        small_radius,
        fade_stops([240, 80, 50, 255])?,
        GradientExtend::Clamp,
    )?;
    let steep_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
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
    let sharp_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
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
    let nonzero_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(circle, nonzero_paint);
        Ok(())
    })?;
    assert_eq!(
        nonzero_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let src_blend = radial_paint(
        center,
        radius,
        fade_stops([90, 140, 255, 80])?,
        GradientExtend::Clamp,
    )?
    .with_blend(BlendMode::Src);
    let src_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(circle, src_blend);
        Ok(())
    })?;
    assert_eq!(
        src_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );
    Ok(())
}

#[test]
fn hdr_working_space_decomposes_only_strictly_inset_radial_disks() -> Result<(), GpuDrawError> {
    let center = [300.0, 300.0];
    let radius = 280.0;
    let circle = circle_rect(center, radius)?;
    let flush = radial_paint(
        center,
        radius,
        fade_stops([90, 140, 255, 90])?,
        GradientExtend::Clamp,
    )?;
    let flush_hdr = pack_specialized_in_space(600, WorkingSpace::LinearRec2020, |leaf| {
        leaf.fill_rounded_rect(circle, flush);
        Ok(())
    })?;
    assert_eq!(
        flush_hdr.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let inset = radial_paint(
        center,
        radius - 4.0,
        fade_stops([90, 140, 255, 255])?,
        GradientExtend::Clamp,
    )?;
    let inset_hdr = pack_specialized_in_space(600, WorkingSpace::LinearRec2020, |leaf| {
        leaf.fill_rounded_rect(circle, inset);
        Ok(())
    })?;
    assert_eq!(inset_hdr.groups(), [MenuGroup::Rects.group()]);
    Ok(())
}

#[test]
fn decal_with_nonzero_last_stop_decomposes_only_when_strictly_inset() -> Result<(), GpuDrawError> {
    let center = [256.0, 256.0];
    let radius = 200.0;
    let circle = circle_rect(center, radius)?;
    let nonzero_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(255, 110, 180, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(255, 110, 180, 180),
        )],
    )?;
    let flush_decal = radial_paint(center, radius, nonzero_stops.clone(), GradientExtend::Decal)?;
    let flush_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(circle, flush_decal);
        Ok(())
    })?;
    assert_eq!(
        flush_packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let inset_decal = radial_paint(center, radius - 4.0, nonzero_stops, GradientExtend::Decal)?;
    let inset_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(circle, inset_decal);
        Ok(())
    })?;
    assert_eq!(inset_packed.groups(), [MenuGroup::Rects.group()]);
    Ok(())
}

#[test]
fn off_center_transformed_and_group_opacity_radial_disks_decompose() -> Result<(), GpuDrawError> {
    let local_center = [128.0, 128.0];
    let outer = circle_rect(local_center, 110.0)?;
    let similarity = AffineTransform::new([-2.0, 0.0, 0.0, 2.0, 512.0, 0.0])?;
    let off_paint = radial_paint(
        [140.0, 118.0],
        90.0,
        fade_stops([90, 140, 255, 120])?,
        GradientExtend::Clamp,
    )?;
    let off_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.transformed(similarity, |transformed| {
            transformed.fill_rounded_rect(outer, off_paint);
        });
        Ok(())
    })?;
    assert_eq!(off_packed.groups(), [MenuGroup::Rects.group()]);

    let stretch = AffineTransform::new([2.0, 0.0, 0.0, 1.0, 0.0, 0.0])?;
    let stretched_paint = radial_paint(
        local_center,
        110.0,
        fade_stops([90, 140, 255, 80])?,
        GradientExtend::Clamp,
    )?;
    let stretched_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.transformed(stretch, |transformed| {
            transformed.fill_rounded_rect(outer, stretched_paint);
        });
        Ok(())
    })?;
    assert!(
        stretched_packed
            .groups()
            .contains(&MenuGroup::AxisRounded.group()),
        "non-similarity scale should keep AxisRounded: {:?}",
        stretched_packed.groups()
    );

    let center = [256.0, 256.0];
    let small_radius = 60.0;
    let small_circle = circle_rect(center, small_radius)?;
    let steep_paint = radial_paint(
        center,
        small_radius,
        fade_stops([240, 80, 50, 255])?,
        GradientExtend::Clamp,
    )?;
    let opacity_group = Group::with_opacity(UnitInterval::new(0.1)?);
    let dimmed_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.grouped(opacity_group, |group| {
            group.fill_rounded_rect(small_circle, steep_paint);
        });
        Ok(())
    })?;
    assert_eq!(dimmed_packed.groups(), [MenuGroup::Rects.group()]);
    Ok(())
}

#[test]
fn elliptical_corners_and_box_or_placement_clips_preserve_exact_routing() -> Result<(), GpuDrawError>
{
    let center = [256.0, 256.0];
    let elliptical = RoundedRect::new(
        PixelRect::from_edges(56.0, 96.0, 456.0, 416.0)?,
        CornerRadii::new(
            CornerRadius::elliptical(200.0, 160.0)?,
            CornerRadius::elliptical(200.0, 160.0)?,
            CornerRadius::elliptical(200.0, 160.0)?,
            CornerRadius::elliptical(200.0, 160.0)?,
        ),
    );
    let ellip_paint = radial_paint(
        center,
        160.0,
        fade_stops([240, 80, 50, 255])?,
        GradientExtend::Clamp,
    )?;
    let ellip_packed = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(elliptical, ellip_paint);
        Ok(())
    })?;
    assert!(
        ellip_packed
            .groups()
            .contains(&MenuGroup::AxisRounded.group()),
        "elliptical corner with steep flush disk should keep AxisRounded: {:?}",
        ellip_packed.groups()
    );

    let orb = circle_rect(center, 240.0)?;
    let orb_paint = radial_paint(
        center,
        240.0,
        fade_stops([90, 140, 255, 80])?,
        GradientExtend::Clamp,
    )?;
    let box_clip = RoundedRect::sharp(PixelRect::from_edges(40.5, 40.5, 470.5, 470.5)?);
    let box_clipped = pack_specialized_in_space(512, WorkingSpace::LinearSrgb, |leaf| {
        leaf.clipped(box_clip, |clipped| {
            clipped.fill_rounded_rect(orb, orb_paint.clone());
        });
        Ok(())
    })?;
    assert_eq!(box_clipped.groups(), [MenuGroup::PartialRects.group()]);

    let extent = PixelExtent::new(512, 512)?;
    let mut session = FrameSession::default();
    let leaf = RetainedLeaf::record(|retained| {
        retained.fill_rounded_rect(orb, orb_paint);
    })?;
    let mut draft = session.begin(extent);
    draft.draw(|root| {
        root.clipped(box_clip, |clipped| {
            clipped.place_retained(&leaf);
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;
    packer.pack_plan_in_space(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        WorkingSpace::LinearSrgb,
        true,
    )?;
    let placement_groups: Vec<_> = packer
        .frame
        .steps
        .iter()
        .flat_map(crate::Step::runs)
        .filter_map(|run| match run.shading {
            crate::Shading::Built(.., group) => Some(group),
            crate::Shading::Program(..) | crate::Shading::External(..) => None,
        })
        .collect();
    assert_eq!(placement_groups, [MenuGroup::PartialRects.group()]);
    Ok(())
}

fn pack_plan_groups_in_space(
    extent: PixelExtent,
    working_space: WorkingSpace,
    draw: impl FnOnce(&mut lavashell_draw::LeafDraft),
) -> Result<Vec<(lavashell_draw_shaders::ShaderGroup, Vec<InstanceRecord>)>, GpuDrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(draw);
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;
    packer.pack_plan_in_space(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        working_space,
        true,
    )?;
    let mut runs = Vec::new();
    for run in packer.frame.steps.iter().flat_map(crate::Step::runs) {
        let crate::Shading::Built(.., group) = run.shading else {
            continue;
        };
        let start =
            usize::try_from(run.instances.start).map_err(|_range| DrawError::GeometryOverflow)?;
        let end =
            usize::try_from(run.instances.end).map_err(|_range| DrawError::GeometryOverflow)?;
        let instances = packer.frame.instance_order[start..end]
            .iter()
            .filter_map(|&index| {
                usize::try_from(index)
                    .ok()
                    .and_then(|at| packer.frame.range.instances.get(at).copied())
            })
            .collect();
        runs.push((group, instances));
    }
    Ok(runs)
}

#[test]
fn offscreen_scaled_and_straight_clipped_radial_orbs_use_full_cover_rects()
-> Result<(), GpuDrawError> {
    let viewport = PixelExtent::new(1440, 3120)?;
    let orb = circle_rect([345.0, 600.0], 770.0)?;
    let paint = radial_paint(
        [345.0, 600.0],
        770.0,
        fade_stops([90, 140, 255, 102])?,
        GradientExtend::Clamp,
    )?;
    let box_clip = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 1440.0, 3120.0)?);
    let assert_full_cover_rects =
        |runs: &[(lavashell_draw_shaders::ShaderGroup, Vec<InstanceRecord>)]| {
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].0, MenuGroup::Rects.group());
            assert_ne!(runs[0].1.len(), 0);
            assert!(runs[0].1.iter().all(|instance| {
                instance.shape[0] == ShapeKind::Rect.code()
                    && instance.shape[2] == 1
                    && instance.paint[0] == BrushKind::Ramp.code()
            }));
        };
    let clipped_runs = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.clipped(box_clip, |clipped| {
            clipped.fill_rounded_rect(orb, paint.clone());
        });
    })?;
    assert_full_cover_rects(&clipped_runs);

    let dpi_scale = AffineTransform::scale(3.0, 3.0)?;
    let scaled_orb = circle_rect([115.0, 200.0], 256.0)?;
    let scaled_paint = radial_paint(
        [115.0, 200.0],
        256.0,
        fade_stops([120, 90, 255, 102])?,
        GradientExtend::Clamp,
    )?;
    let scaled_runs = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.transformed(dpi_scale, |scaled| {
            scaled.fill_rounded_rect(scaled_orb, scaled_paint);
        });
    })?;
    assert_full_cover_rects(&scaled_runs);

    let fractional_orb = circle_rect([345.3, 600.7], 770.2)?;
    let fractional_paint = radial_paint(
        [345.3, 600.7],
        770.2,
        fade_stops([90, 180, 255, 96])?,
        GradientExtend::Clamp,
    )?;
    let fractional_runs = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(fractional_orb, fractional_paint);
    })?;
    assert_full_cover_rects(&fractional_runs);

    let promoted_runs = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.clipped(orb, |clipped| {
            clipped.fill_rounded_rect(box_clip, paint.clone());
        });
    })?;
    assert_full_cover_rects(&promoted_runs);

    let straight_edge = |left: f64| -> Result<RoundedRect, DrawError> {
        Ok(RoundedRect::new(
            PixelRect::from_edges(left, -170.0, 1115.0, 1370.0)?,
            CornerRadii::new(
                CornerRadius::ZERO,
                CornerRadius::circular(770.0)?,
                CornerRadius::circular(770.0)?,
                CornerRadius::ZERO,
            ),
        ))
    };
    let integer_straight_shape = straight_edge(0.0)?;
    let integer_straight = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(integer_straight_shape, paint.clone());
    })?;
    assert_full_cover_rects(&integer_straight);
    let fractional_straight_shape = straight_edge(0.5)?;
    let fractional_straight =
        pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
            leaf.fill_rounded_rect(fractional_straight_shape, paint.clone());
        })?;
    assert_eq!(fractional_straight.len(), 1);
    assert_eq!(fractional_straight[0].0, MenuGroup::PartialRects.group());

    let rounded_placement = RoundedRect::new(
        PixelRect::from_edges(100.0, 100.0, 900.0, 900.0)?,
        CornerRadii::uniform(64.0)?,
    );
    let leaf = RetainedLeaf::record(|retained| retained.fill_rounded_rect(orb, paint))?;
    let placement_runs = pack_plan_groups_in_space(viewport, WorkingSpace::LinearSrgb, |root| {
        root.clipped(rounded_placement, |clipped| clipped.place_retained(&leaf));
    })?;
    assert!(
        placement_runs
            .iter()
            .any(|(group, _instances)| *group != MenuGroup::Rects.group())
    );
    Ok(())
}

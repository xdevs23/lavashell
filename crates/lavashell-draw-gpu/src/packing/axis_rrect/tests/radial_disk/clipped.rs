// SPDX-License-Identifier: GPL-3.0-only
use super::{PackedRadialRun, circle_rect, fade_stops, pack_plan_runs_in_space, radial_paint};
use crate::WorkingSpace;
use crate::error::GpuDrawError;
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, GradientExtend, PixelExtent, PixelRect,
    RetainedLeaf, RoundedRect,
};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{Brushing, MenuGroup};

fn assert_full_cover_rects(runs: &[PackedRadialRun]) {
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].brushing, Brushing::Ramp);
    assert_eq!(runs[0].group, MenuGroup::Rects.group());
    assert_ne!(runs[0].instance_count, 0);
    assert!(runs[0].frame_instances.iter().all(|instance| {
        instance.shape[0] == ShapeKind::Rect.code()
            && instance.shape[2] == 1
            && instance.paint[0] == BrushKind::Ramp.code()
    }));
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
    let clipped_runs = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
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
    let scaled_runs = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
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
    let fractional_runs = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(fractional_orb, fractional_paint);
    })?;
    assert_full_cover_rects(&fractional_runs);

    let promoted_runs = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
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
    let integer_straight = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
        leaf.fill_rounded_rect(integer_straight_shape, paint.clone());
    })?;
    assert_full_cover_rects(&integer_straight);
    let fractional_straight_shape = straight_edge(0.5)?;
    let fractional_straight =
        pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |leaf| {
            leaf.fill_rounded_rect(fractional_straight_shape, paint);
        })?;
    assert_eq!(fractional_straight.len(), 1);
    assert_eq!(
        fractional_straight[0].group,
        MenuGroup::PartialRects.group()
    );
    Ok(())
}

#[test]
fn straight_edge_hdr_and_rounded_placement_clips_preserve_exact_routing() -> Result<(), GpuDrawError>
{
    let hdr_extent = PixelExtent::new(512, 512)?;
    let straight_cut_shape = RoundedRect::new(
        PixelRect::from_edges(0.0, 20.0, 220.0, 380.0)?,
        CornerRadii::new(
            CornerRadius::ZERO,
            CornerRadius::circular(180.0)?,
            CornerRadius::circular(180.0)?,
            CornerRadius::ZERO,
        ),
    );
    let inset_hdr_paint = radial_paint(
        [40.0, 200.0],
        120.0,
        fade_stops([90, 140, 255, 255])?,
        GradientExtend::Clamp,
    )?;
    let inset_hdr_runs =
        pack_plan_runs_in_space(hdr_extent, WorkingSpace::LinearRec2020, |leaf| {
            leaf.fill_rounded_rect(straight_cut_shape, inset_hdr_paint);
        })?;
    assert_full_cover_rects(&inset_hdr_runs);

    let flush_hdr_paint = radial_paint(
        [40.0, 200.0],
        180.0,
        fade_stops([90, 140, 255, 90])?,
        GradientExtend::Clamp,
    )?;
    let flush_hdr_runs =
        pack_plan_runs_in_space(hdr_extent, WorkingSpace::LinearRec2020, |leaf| {
            leaf.fill_rounded_rect(straight_cut_shape, flush_hdr_paint);
        })?;
    let flush_hdr_groups: Vec<_> = flush_hdr_runs.iter().map(|run| run.group).collect();
    assert_eq!(
        flush_hdr_groups,
        [MenuGroup::Rects.group(), MenuGroup::AxisRounded.group()]
    );

    let viewport = PixelExtent::new(1440, 3120)?;
    let orb = circle_rect([345.0, 600.0], 770.0)?;
    let paint = radial_paint(
        [345.0, 600.0],
        770.0,
        fade_stops([90, 140, 255, 102])?,
        GradientExtend::Clamp,
    )?;
    let crossing_clip = RoundedRect::new(
        PixelRect::from_edges(100.0, 100.0, 900.0, 900.0)?,
        CornerRadii::uniform(64.0)?,
    );
    let crossing_leaf = RetainedLeaf::record(|retained| retained.fill_rounded_rect(orb, paint))?;
    let crossing_runs = pack_plan_runs_in_space(viewport, WorkingSpace::LinearSrgb, |root| {
        root.clipped(crossing_clip, |clipped| {
            clipped.place_retained(&crossing_leaf);
        });
    })?;
    let crossing_groups: Vec<_> = crossing_runs.iter().map(|run| run.group).collect();
    assert_eq!(crossing_groups, [MenuGroup::Clipped.group()]);

    let cleared_extent = PixelExtent::new(800, 800)?;
    let inner_orb = circle_rect([400.0, 400.0], 240.0)?;
    let inner_paint = radial_paint(
        [400.0, 400.0],
        240.0,
        fade_stops([90, 140, 255, 90])?,
        GradientExtend::Clamp,
    )?;
    let clearing_clip = RoundedRect::new(
        PixelRect::from_edges(0.0, 0.0, 800.0, 800.0)?,
        CornerRadii::uniform(32.0)?,
    );
    let clearing_leaf =
        RetainedLeaf::record(|retained| retained.fill_rounded_rect(inner_orb, inner_paint))?;
    let clearing_runs =
        pack_plan_runs_in_space(cleared_extent, WorkingSpace::LinearSrgb, |root| {
            root.clipped(clearing_clip, |clipped| {
                clipped.place_retained(&clearing_leaf);
            });
        })?;
    assert_full_cover_rects(&clearing_runs);
    Ok(())
}

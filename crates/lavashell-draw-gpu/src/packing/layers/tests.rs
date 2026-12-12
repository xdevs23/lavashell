// SPDX-License-Identifier: GPL-3.0-only
mod following_split;

use crate::error::GpuDrawError;
use crate::packing::FrameData;
use crate::packing::test_support::{NoExternalImages, SurfacePacker};
use crate::steps::{Shading, Step};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlendMode, BlurEdgeMode, CornerRadii, FramePlanner,
    FrameSession, Group, LeafDraft, OutputColorSpace, Paint, PixelExtent, PixelRect,
    PositiveScalar, RetainedLeaf, RoundedRect, TimingLabel, UnitInterval, WorkingColor,
};
use lavashell_draw_shaders::{BlendRoute, Brushing, DualSource, MenuGroup, Partition};
use lavashell_test_draw_gpu::StandInSampling;

fn pack_specialized_frame(
    width: u32,
    height: u32,
    dual_source: DualSource,
    record: impl FnOnce(&mut LeafDraft) -> Result<(), GpuDrawError>,
) -> Result<FrameData<StandInSampling>, GpuDrawError> {
    let extent = PixelExtent::new(width, height)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let mut drawn = Ok(());
    draft.draw(|leaf| drawn = record(leaf));
    drawn?;
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::with_partition(width.max(height), Partition::specialized())?;
    packer.dual_source = dual_source;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        true,
    )?;
    Ok(packer.frame)
}

fn pack_frame(
    width: u32,
    height: u32,
    commit: bool,
    record: impl FnOnce(&mut LeafDraft) -> Result<(), GpuDrawError>,
) -> Result<FrameData<StandInSampling>, GpuDrawError> {
    let extent = PixelExtent::new(width, height)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let mut drawn = Ok(());
    draft.draw(|leaf| drawn = record(leaf));
    drawn?;
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::new(width.max(height))?;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        commit,
    )?;
    Ok(packer.frame)
}

fn pack_scene(
    width: u32,
    height: u32,
    commit: bool,
    record: impl FnOnce(&mut LeafDraft) -> Result<(), GpuDrawError>,
) -> Result<Vec<Step<StandInSampling>>, GpuDrawError> {
    Ok(pack_frame(width, height, commit, record)?.steps)
}

fn sharp_rect(left: f64, top: f64, right: f64, bottom: f64) -> Result<RoundedRect, GpuDrawError> {
    Ok(RoundedRect::sharp(PixelRect::from_edges(
        left, top, right, bottom,
    )?))
}

fn blur_box(region: RoundedRect, sigma: f64) -> Result<BackdropBlur, GpuDrawError> {
    Ok(BackdropBlur {
        region,
        sigma: PositiveScalar::new(sigma)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    })
}

fn backdrop_steps(steps: &[Step<StandInSampling>]) -> Vec<(usize, usize)> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Backdrop {
                blurs, following, ..
            } => Some((blurs.count(), following.len())),
            Step::Geometry { .. } | Step::Composite { .. } => None,
        })
        .collect()
}

#[test]
fn consecutive_disjoint_same_level_backdrops_batch_with_following_geometry()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let steps = pack_scene(400, 1000, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 1000.0)?, paint.clone());
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 400.0, 120.0)?, 12.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(20.0, 860.0, 380.0, 980.0)?, 12.0)?);
        leaf.fill_rounded_rect(sharp_rect(40.0, 880.0, 120.0, 940.0)?, paint);
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&steps), [(2, 1)]);
    Ok(())
}

#[test]
fn backdrops_stay_separate_when_later_blur_read_overlaps_earlier_written()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let steps = pack_scene(400, 400, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 400.0)?, paint);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 400.0, 100.0)?, 10.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 108.0, 400.0, 208.0)?, 10.0)?);
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&steps), [(1, 0), (1, 0)]);
    Ok(())
}

#[test]
fn backdrops_stay_separate_when_pyramid_levels_differ() -> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let steps = pack_scene(400, 1000, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 1000.0)?, paint);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 400.0, 120.0)?, 2.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 860.0, 400.0, 980.0)?, 24.0)?);
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&steps), [(1, 0), (1, 0)]);
    Ok(())
}

#[test]
fn backdrops_stay_separate_when_timing_labels_or_intervening_geometry_or_fades_prevent_batching()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let top_blur = blur_box(sharp_rect(0.0, 0.0, 400.0, 120.0)?, 12.0)?;
    let bottom_blur = blur_box(sharp_rect(0.0, 860.0, 400.0, 980.0)?, 12.0)?;
    let timed_steps = pack_scene(400, 1000, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 1000.0)?, paint.clone());
        leaf.timed(TimingLabel::numbered(1), |timed| {
            timed.backdrop_blur(top_blur);
        });
        leaf.timed(TimingLabel::numbered(2), |timed| {
            timed.backdrop_blur(bottom_blur);
        });
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&timed_steps), [(1, 0), (1, 0)]);

    let intervening_steps = pack_scene(400, 1000, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 1000.0)?, paint.clone());
        leaf.backdrop_blur(top_blur);
        leaf.fill_rounded_rect(sharp_rect(10.0, 0.0, 20.0, 1000.0)?, paint.clone());
        leaf.backdrop_blur(bottom_blur);
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&intervening_steps), [(1, 1), (1, 0)]);

    let faded_steps = pack_scene(400, 1000, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 1000.0)?, paint);
        leaf.grouped(Group::with_opacity(UnitInterval::new(0.5)?), |group| {
            group.backdrop_blur(top_blur);
            group.backdrop_blur(bottom_blur);
        });
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&faded_steps), [(1, 0), (1, 0)]);
    Ok(())
}

#[test]
fn backdrops_stay_separate_when_packed_scratch_exceeds_capacity() -> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let steps = pack_scene(400, 400, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 400.0)?, paint);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 400.0, 180.0)?, 6.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 220.0, 400.0, 400.0)?, 6.0)?);
        Ok(())
    })?;
    assert_eq!(backdrop_steps(&steps), [(1, 0), (1, 0)]);
    Ok(())
}

#[test]
fn axis_rounded_backdrop_splits_interior_to_overwrite_rects_and_rim_to_axis_rounded()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let dock = RoundedRect::new(
        PixelRect::from_edges(40.0, 200.0, 360.0, 320.0)?,
        CornerRadii::uniform(24.0)?,
    );
    let sharp = sharp_rect(0.0, 0.0, 400.0, 100.0)?;
    let frame = pack_specialized_frame(400, 400, DualSource::Supported, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 400.0)?, paint);
        leaf.backdrop_blur(blur_box(sharp, 8.0)?);
        leaf.backdrop_blur(blur_box(dock, 8.0)?);
        Ok(())
    })?;
    let mut blur_runs = Vec::new();
    for step in &frame.steps {
        if let Step::Backdrop { blurs, .. } = step {
            for draw in blurs.iter() {
                let summary: Vec<_> = draw
                    .runs
                    .iter()
                    .map(|run| (run.shading, run.route))
                    .collect();
                blur_runs.push(summary);
            }
        }
    }
    let rects = Shading::Built(Brushing::Layer, MenuGroup::Rects.group());
    let axis = Shading::Built(Brushing::Layer, MenuGroup::AxisRounded.group());
    let dual_src = BlendRoute::DualSource(BlendMode::Src);
    assert_eq!(
        blur_runs,
        [
            vec![(rects, BlendRoute::Overwrite)],
            vec![(rects, BlendRoute::Overwrite), (axis, dual_src)],
        ]
    );
    Ok(())
}

#[test]
fn fractional_clip_disables_backdrop_overwrite_while_enclosing_fractional_clip_keeps_it()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let glass = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 200.0, 160.0)?,
        CornerRadii::uniform(16.0)?,
    );
    let blur = blur_box(glass, 6.0)?;
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.backdrop_blur(blur);
    })?;
    let cutting_clip = sharp_rect(60.5, 40.0, 200.0, 160.0)?;
    let cut_frame = pack_specialized_frame(256, 256, DualSource::Supported, |root| {
        root.fill_rounded_rect(sharp_rect(0.0, 0.0, 256.0, 256.0)?, paint.clone());
        root.clipped(cutting_clip, |clipped| {
            clipped.place_retained(&leaf);
        });
        Ok(())
    })?;
    let cut_routes: Vec<_> = cut_frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route))
        .collect();
    let rects = Shading::Built(Brushing::Layer, MenuGroup::Rects.group());
    let partial = Shading::Built(Brushing::Layer, MenuGroup::PartialRects.group());
    let axis = Shading::Built(Brushing::Layer, MenuGroup::AxisRounded.group());
    let dual_src = BlendRoute::DualSource(BlendMode::Src);
    assert_eq!(cut_routes, [(partial, dual_src), (axis, dual_src)]);

    let enclosing_clip = sharp_rect(20.5, 20.5, 220.5, 220.5)?;
    let enclosed_frame = pack_specialized_frame(256, 256, DualSource::Supported, |root| {
        root.fill_rounded_rect(sharp_rect(0.0, 0.0, 256.0, 256.0)?, paint.clone());
        root.clipped(enclosing_clip, |clipped| {
            clipped.place_retained(&leaf);
        });
        Ok(())
    })?;
    let enclosed_routes: Vec<_> = enclosed_frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route))
        .collect();
    assert_eq!(
        enclosed_routes,
        [(rects, BlendRoute::Overwrite), (axis, dual_src)]
    );

    let rotated_frame = pack_specialized_frame(256, 256, DualSource::Supported, |root| {
        root.fill_rounded_rect(sharp_rect(0.0, 0.0, 256.0, 256.0)?, paint);
        root.transformed(AffineTransform::rotation(0.25)?, |rotated| {
            rotated.backdrop_blur(blur);
        });
        Ok(())
    })?;
    let rotated_routes: Vec<_> = rotated_frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route))
        .collect();
    assert_eq!(
        rotated_routes,
        [(
            Shading::Built(Brushing::Layer, MenuGroup::Curves.group()),
            dual_src
        )]
    );
    Ok(())
}

#[test]
fn axis_rounded_backdrop_without_dual_source_orders_destination_reading_rim_before_overwrite_interior()
-> Result<(), GpuDrawError> {
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 200, 230, 255));
    let dock = RoundedRect::new(
        PixelRect::from_edges(40.0, 200.0, 360.0, 320.0)?,
        CornerRadii::uniform(24.0)?,
    );
    let frame = pack_specialized_frame(400, 400, DualSource::Unsupported, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 400.0, 400.0)?, paint);
        leaf.backdrop_blur(blur_box(dock, 8.0)?);
        Ok(())
    })?;
    let layer_runs: Vec<_> = frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route, run.reads.is_some()))
        .collect();
    assert_eq!(
        layer_runs,
        [
            (
                Shading::Built(Brushing::Layer, MenuGroup::AxisRounded.group()),
                BlendRoute::DestinationRead,
                true,
            ),
            (
                Shading::Built(Brushing::Layer, MenuGroup::Rects.group()),
                BlendRoute::Overwrite,
                false,
            ),
        ]
    );
    Ok(())
}

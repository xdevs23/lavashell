// SPDX-License-Identifier: GPL-3.0-only
mod following_split;

use crate::error::GpuDrawError;
use crate::packing::FrameData;
use crate::packing::test_support::{NoExternalImages, SurfacePacker};
use crate::steps::Step;
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, FramePlanner, FrameSession, Group, LeafDraft, OutputColorSpace,
    Paint, PixelExtent, PixelRect, PositiveScalar, RoundedRect, TimingLabel, UnitInterval,
    WorkingColor,
};
use lavashell_test_draw_gpu::StandInSampling;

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

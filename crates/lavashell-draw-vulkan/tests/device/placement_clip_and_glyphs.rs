// SPDX-License-Identifier: GPL-3.0-only
use super::glyphs::{Line, ink};
use super::pack_support::pack_specialized;
use super::parity::solid;
use super::{
    VulkanTestFailure, on_target, parity_on_target, parity_with_reference, record, rect, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, DrawError, FramePlanner, FrameSession, GlyphMaskKind, GradientExtend,
    GradientKind, GradientSpec, GradientStop, GradientStops, InterpolationSpace, Paint,
    PixelExtent, RetainedLeaf, RoundedRect, UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_gpu::{FrameData, Shading, Step};
use lavashell_draw_shaders::{Brushing, MenuGroup, ShaderGroup};
use lavashell_test_draw_gpu::StandInSampling;
use std::sync::Arc;

fn tile_ramp(side: f64) -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(236, 94, 52, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(48, 128, 242, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(side, side)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?)))
}

fn built_groups(frame: &FrameData<StandInSampling>) -> Vec<(Brushing, ShaderGroup)> {
    frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter_map(|run| match run.shading {
            Shading::Built(brushing, group) => Some((brushing, group)),
            Shading::Program(..) | Shading::External(..) => None,
        })
        .collect()
}

#[test]
fn placement_clipped_sharp_rects_promote_to_axis_rounded_and_match_reference_across_clip_changes()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(320, 260)?;
    let sharp_tile = RoundedRect::sharp(rect(0.0, 0.0, 128.0, 128.0)?);
    let top_half = RoundedRect::sharp(rect(0.0, 0.0, 108.0, 48.0)?);
    let bottom_half = RoundedRect::sharp(rect(0.0, 56.0, 108.0, 108.0)?);
    let ramp = tile_ramp(128.0)?;
    let tile_leaf = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(sharp_tile, ramp.clone());
    })?;
    let pair_leaf = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(top_half, solid(240, 195, 70, 255));
        leaf.fill_rounded_rect(bottom_half, solid(72, 205, 148, 255));
    })?;
    let exact_clip = rounded([16.0, 16.0, 144.0, 144.0], 24.0)?;
    let shifted_clip = rounded([48.0, 32.0, 176.0, 160.0], 24.0)?;
    let tight_clip = rounded([48.0, 32.0, 176.0, 160.0], 10.0)?;
    let pair_clip = rounded([176.0, 20.0, 284.0, 128.0], 20.0)?;
    let partial_clip = rounded([176.0, 144.0, 281.0, 249.0], 18.0)?;

    let shift_exact = AffineTransform::translation(16.0, 16.0)?;
    let shift_moved = AffineTransform::translation(48.0, 32.0)?;
    let shift_pair = AffineTransform::translation(176.0, 20.0)?;
    let shift_partial = AffineTransform::translation(166.5, 134.5)?;

    let mut frame1_session = FrameSession::default();
    let frame1 = record(&mut frame1_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(14, 18, 28, 255));
        draft.draw(|leaf| {
            leaf.clipped(exact_clip, |clipped| {
                clipped.transformed(shift_exact, |moved| moved.place_retained(&tile_leaf));
            });
            leaf.clipped(pair_clip, |clipped| {
                clipped.transformed(shift_pair, |moved| moved.place_retained(&pair_leaf));
            });
            leaf.clipped(partial_clip, |clipped| {
                clipped.transformed(shift_partial, |moved| moved.place_retained(&tile_leaf));
            });
        });
    });
    let plan1 = FramePlanner::default().plan(frame1)?;
    let groups1 = built_groups(&pack_specialized(&plan1)?);
    assert!(
        groups1
            .iter()
            .all(|&(_, group)| group != MenuGroup::Clipped.group()),
        "expected zero Clipped runs, got {groups1:?}"
    );
    assert!(
        groups1
            .iter()
            .any(|&(_, group)| group == MenuGroup::AxisRounded.group())
    );

    let mut frame2_session = FrameSession::default();
    let frame2 = record(&mut frame2_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(14, 18, 28, 255));
        draft.draw(|leaf| {
            leaf.clipped(shifted_clip, |clipped| {
                clipped.transformed(shift_moved, |moved| moved.place_retained(&tile_leaf));
            });
        });
    });

    let mut frame3_session = FrameSession::default();
    let frame3 = record(&mut frame3_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(14, 18, 28, 255));
        draft.draw(|leaf| {
            leaf.transformed(shift_moved, |moved| moved.place_retained(&tile_leaf));
        });
    });

    let mut frame4_session = FrameSession::default();
    let frame4 = record(&mut frame4_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(14, 18, 28, 255));
        draft.draw(|leaf| {
            leaf.clipped(tight_clip, |clipped| {
                clipped.transformed(shift_moved, |moved| moved.place_retained(&tile_leaf));
            });
        });
    });

    with_test_device(|test_device| {
        on_target(test_device, extent, |test_device, target| {
            parity_on_target(test_device, target, frame1)?
                .assert_within_bounds("placement clipped sharp rects frame 1");
            parity_on_target(test_device, target, frame2)?
                .assert_within_bounds("placement clipped sharp rects rigid shift");
            parity_on_target(test_device, target, frame3)?
                .assert_within_bounds("placement clipped sharp rects unclipped");
            parity_on_target(test_device, target, frame4)?
                .assert_within_bounds("placement clipped sharp rects radius change");
            Ok(())
        })
    })
}

#[test]
fn pill_clipped_glyphs_elide_clipped_when_inside_and_clip_accurately_on_corners()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(192, 128)?;
    let local_pill = rounded([12.0, 12.0, 180.0, 40.0], 14.0)?;
    let retained_pill = rounded([12.0, 50.0, 180.0, 78.0], 14.0)?;
    let corner_pill = rounded([12.0, 88.0, 180.0, 116.0], 14.0)?;

    let local_text = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [28.0, 31.0]).run()?;
    let retained_text = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [28.0, 69.0]).run()?;
    let corner_text = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [13.0, 102.0]).run()?;

    let retained_leaf = RetainedLeaf::record(|leaf| {
        leaf.draw_glyphs(Arc::clone(&retained_text), ink());
    })?;

    let mut inside_session = FrameSession::default();
    let inside_scene = record(&mut inside_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(16, 20, 30, 255));
        draft.draw(|leaf| {
            leaf.clipped(local_pill, |clipped| {
                clipped.draw_glyphs(Arc::clone(&local_text), ink());
            });
            leaf.clipped(retained_pill, |clipped| {
                clipped.place_retained(&retained_leaf);
            });
        });
    });
    let inside_plan = FramePlanner::default().plan(inside_scene)?;
    let inside_groups = built_groups(&pack_specialized(&inside_plan)?);
    assert_eq!(
        inside_groups,
        [(Brushing::Glyph, MenuGroup::Rects.group())],
        "expected pill-enclosed glyphs to coalesce into Glyph+Rects"
    );
    parity_with_reference(inside_scene)?.assert_within_bounds("pill-enclosed glyphs");

    let mut corner_session = FrameSession::default();
    let corner_scene = record(&mut corner_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(16, 20, 30, 255));
        draft.draw(|leaf| {
            leaf.clipped(corner_pill, |clipped| {
                clipped.draw_glyphs(Arc::clone(&corner_text), ink());
            });
        });
    });
    let corner_plan = FramePlanner::default().plan(corner_scene)?;
    let corner_groups = built_groups(&pack_specialized(&corner_plan)?);
    assert!(
        corner_groups
            .iter()
            .any(|&(brushing, group)| brushing == Brushing::Glyph
                && group == MenuGroup::Clipped.group()),
        "expected corner-touching glyphs to keep Clipped, got {corner_groups:?}"
    );
    parity_with_reference(corner_scene)?.assert_within_bounds("corner-clipped glyphs");
    Ok(())
}

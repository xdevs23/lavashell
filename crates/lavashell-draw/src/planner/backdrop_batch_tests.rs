// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, FramePlanner, PassKind, TargetStart, WorkingTargetId};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::BlurEdgeMode;
use crate::color::WorkingColor;
use crate::geometry::{PixelExtent, PixelRect, RoundedRect};
use crate::paint::Paint;
use crate::program::{Program, ProgramCall, ReadsDestination};
use crate::scalar::{NonNegativeScalar, PositiveScalar, UnitInterval};
use crate::scene::{BackdropBlur, FrameSession, Group};
use crate::timing::TimingLabel;

struct SampleBelow;

impl Program for SampleBelow {
    type Parameters = ();
    type Element = ();
    type Reads = ReadsDestination;
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

fn rect(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::sharp(PixelRect::from_edges(
        min_x, min_y, max_x, max_y,
    )?))
}

fn root_geometry_count(plan: &ExecutionPlan) -> usize {
    plan.passes()
        .iter()
        .filter(|pass| {
            matches!(
                pass,
                PassKind::Geometry(geometry) if geometry.target() == WorkingTargetId::ROOT
            )
        })
        .count()
}

fn pass_tags(plan: &ExecutionPlan) -> Vec<&'static str> {
    plan.passes()
        .iter()
        .map(|pass| match pass {
            PassKind::Geometry(_) => "geo",
            PassKind::BackdropBlur(_) => "blur",
            PassKind::CompositeTarget(_) => "comp",
        })
        .collect()
}

#[test]
fn disjoint_header_and_dock_backdrop_blurs_hoist_into_two_root_geometry_passes()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(1440, 3120)?);
    let background = rect(0.0, 0.0, 1440.0, 3120.0)?;
    let top_header = rect(0.0, 0.0, 1440.0, 413.0)?;
    let header_icon = rect(40.0, 80.0, 140.0, 180.0)?;
    let middle_card = rect(40.0, 600.0, 1400.0, 1800.0)?;
    let bottom_dock = rect(0.0, 2714.0, 1440.0, 3078.0)?;
    let dock_icon = rect(120.0, 2760.0, 240.0, 2880.0)?;
    let sigma = PositiveScalar::new(18.0)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(24, 30, 42, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top_header,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(header_icon, solid(255, 255, 255, 220));
        leaf.fill_rounded_rect(middle_card, solid(80, 110, 160, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: bottom_dock,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(240, 200, 90, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 2);
    assert_eq!(pass_tags(&plan), ["geo", "blur", "blur", "geo"]);
    Ok(())
}

#[test]
fn geometry_overlapping_both_backdrops_prevents_hoisting() -> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(1440, 3120)?);
    let background = rect(0.0, 0.0, 1440.0, 3120.0)?;
    let top_header = rect(0.0, 0.0, 1440.0, 413.0)?;
    let bridging_card = rect(40.0, 380.0, 1400.0, 2705.0)?;
    let bottom_dock = rect(0.0, 2714.0, 1440.0, 3078.0)?;
    let dock_icon = rect(120.0, 2760.0, 240.0, 2880.0)?;
    let sigma = PositiveScalar::new(18.0)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(24, 30, 42, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top_header,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(bridging_card, solid(200, 90, 60, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: bottom_dock,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(240, 200, 90, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 3);
    assert_eq!(pass_tags(&plan), ["geo", "blur", "geo", "blur", "geo"]);
    Ok(())
}

#[test]
fn overlapping_composite_target_prevents_hoisting_later_backdrop_blur() -> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let top = rect(0.0, 0.0, 400.0, 120.0)?;
    let bottom = rect(0.0, 640.0, 400.0, 760.0)?;
    let overlapping_group_card = rect(20.0, 600.0, 380.0, 700.0)?;
    let overlapping_second = rect(40.0, 620.0, 360.0, 680.0)?;
    let dock_icon = rect(60.0, 660.0, 120.0, 720.0)?;
    let sigma = PositiveScalar::new(10.0)?;
    let half = UnitInterval::new(0.5)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 20, 30, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.grouped(
            Group {
                opacity: half,
                blend: BlendMode::SrcOver,
                blur: None,
                program: None,
            },
            |grouped| {
                grouped.fill_rounded_rect(overlapping_group_card, solid(180, 40, 40, 255));
                grouped.fill_rounded_rect(overlapping_second, solid(40, 180, 40, 255));
            },
        );
        leaf.backdrop_blur(BackdropBlur {
            region: bottom,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(255, 255, 255, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 2);
    assert_eq!(
        pass_tags(&plan),
        ["geo", "blur", "geo", "comp", "blur", "geo"]
    );
    Ok(())
}

#[test]
fn three_disjoint_backdrop_blurs_batch_together_with_two_root_geometry_passes()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 1200)?);
    let background = rect(0.0, 0.0, 400.0, 1200.0)?;
    let first = rect(0.0, 0.0, 400.0, 100.0)?;
    let second = rect(0.0, 500.0, 400.0, 600.0)?;
    let third = rect(0.0, 1000.0, 400.0, 1100.0)?;
    let badge_a = rect(20.0, 20.0, 80.0, 80.0)?;
    let badge_b = rect(20.0, 520.0, 80.0, 580.0)?;
    let badge_c = rect(20.0, 1020.0, 80.0, 1080.0)?;
    let sigma = PositiveScalar::new(8.0)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: first,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(badge_a, solid(255, 100, 100, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: second,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(badge_b, solid(100, 255, 100, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: third,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(badge_c, solid(100, 100, 255, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 2);
    assert_eq!(pass_tags(&plan), ["geo", "blur", "blur", "blur", "geo"]);
    Ok(())
}

#[test]
fn destination_reading_program_reading_hoisted_blur_written_area_prevents_hoisting()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let top = rect(0.0, 0.0, 400.0, 100.0)?;
    let reader = rect(40.0, 520.0, 360.0, 580.0)?;
    let bottom = rect(0.0, 660.0, 400.0, 760.0)?;
    let dock_icon = rect(40.0, 680.0, 120.0, 740.0)?;
    let sigma = PositiveScalar::new(4.0)?;
    let program = ProgramCall::<SampleBelow>::new(
        (),
        [],
        ReadsDestination {
            reach: NonNegativeScalar::new(100.0)?,
            blur: None,
        },
    );
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.run_program(reader, program);
        leaf.backdrop_blur(BackdropBlur {
            region: bottom,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(255, 220, 100, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 3);
    assert_eq!(pass_tags(&plan), ["geo", "blur", "geo", "blur", "geo"]);
    Ok(())
}

#[test]
fn copy_of_target_and_reads_through_fades_overlapping_hoisted_blur_prevent_hoisting()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let top = rect(0.0, 0.0, 400.0, 100.0)?;
    let faded_reader = rect(40.0, 520.0, 360.0, 580.0)?;
    let bottom = rect(0.0, 660.0, 400.0, 760.0)?;
    let dock_icon = rect(40.0, 680.0, 120.0, 740.0)?;
    let sigma = PositiveScalar::new(4.0)?;
    let half = UnitInterval::new(0.5)?;
    let program = ProgramCall::<SampleBelow>::new(
        (),
        [],
        ReadsDestination {
            reach: NonNegativeScalar::new(100.0)?,
            blur: None,
        },
    );
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.grouped(Group::with_opacity(half), |faded| {
            faded.run_program(faded_reader, program);
        });
        leaf.backdrop_blur(BackdropBlur {
            region: bottom,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(255, 220, 100, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert!(plan.passes().iter().any(|pass| {
        matches!(
            pass,
            PassKind::Geometry(geometry)
                if geometry.start() == Some(TargetStart::CopyOf(WorkingTargetId::ROOT))
        )
    }));
    assert_eq!(
        pass_tags(&plan),
        ["geo", "blur", "geo", "comp", "blur", "geo"]
    );
    Ok(())
}

#[test]
fn inner_backdrop_blur_reading_through_fades_into_hoisted_blur_prevents_hoisting()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let top = rect(0.0, 0.0, 400.0, 100.0)?;
    let inner_blur = rect(40.0, 560.0, 360.0, 620.0)?;
    let bottom = rect(0.0, 650.0, 400.0, 760.0)?;
    let dock_icon = rect(40.0, 680.0, 120.0, 740.0)?;
    let small_sigma = PositiveScalar::new(4.0)?;
    let wide_sigma = PositiveScalar::new(20.0)?;
    let half = UnitInterval::new(0.5)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: top,
            sigma: small_sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.grouped(Group::with_opacity(half), |faded| {
            faded.backdrop_blur(BackdropBlur {
                region: inner_blur,
                sigma: wide_sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
        });
        leaf.backdrop_blur(BackdropBlur {
            region: bottom,
            sigma: small_sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(255, 220, 100, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(
        pass_tags(&plan),
        ["geo", "blur", "geo", "blur", "comp", "blur", "geo"]
    );
    Ok(())
}

#[test]
fn differing_timing_labels_prevent_hoisting_across_scope_boundary() -> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let top = rect(0.0, 0.0, 400.0, 100.0)?;
    let middle = rect(40.0, 300.0, 360.0, 400.0)?;
    let bottom = rect(0.0, 660.0, 400.0, 760.0)?;
    let dock_icon = rect(40.0, 680.0, 120.0, 740.0)?;
    let sigma = PositiveScalar::new(8.0)?;
    let header_label = TimingLabel::numbered(1);
    let dock_label = TimingLabel::numbered(2);
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.timed(header_label, |timed| {
            timed.backdrop_blur(BackdropBlur {
                region: top,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
            timed.fill_rounded_rect(middle, solid(80, 120, 200, 255));
        });
        leaf.timed(dock_label, |timed| {
            timed.backdrop_blur(BackdropBlur {
                region: bottom,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
            timed.fill_rounded_rect(dock_icon, solid(240, 200, 80, 255));
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 3);
    assert_eq!(pass_tags(&plan), ["geo", "blur", "geo", "blur", "geo"]);
    Ok(())
}

#[test]
fn overlapping_backdrop_blurs_on_same_target_preserve_order_and_block_crossing()
-> Result<(), DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(400, 800)?);
    let background = rect(0.0, 0.0, 400.0, 800.0)?;
    let first = rect(0.0, 0.0, 400.0, 100.0)?;
    let middle_card = rect(40.0, 80.0, 360.0, 420.0)?;
    let second = rect(0.0, 360.0, 400.0, 520.0)?;
    let third = rect(0.0, 480.0, 400.0, 640.0)?;
    let dock_icon = rect(40.0, 500.0, 120.0, 580.0)?;
    let sigma = PositiveScalar::new(8.0)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, solid(20, 30, 40, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: first,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(middle_card, solid(180, 100, 60, 255));
        leaf.backdrop_blur(BackdropBlur {
            region: second,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.backdrop_blur(BackdropBlur {
            region: third,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_icon, solid(255, 255, 255, 255));
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    assert_eq!(root_geometry_count(&plan), 3);
    assert_eq!(
        pass_tags(&plan),
        ["geo", "blur", "geo", "blur", "blur", "geo"]
    );
    let blur_tops: Vec<f64> = plan
        .passes()
        .iter()
        .filter_map(|pass| match pass {
            PassKind::BackdropBlur(blur) => Some(blur.written().min_y()),
            PassKind::Geometry(_) | PassKind::CompositeTarget(_) => None,
        })
        .collect();
    assert_eq!(blur_tops, [0.0, 360.0, 480.0]);
    Ok(())
}

mod split;

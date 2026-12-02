// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, FramePlanner, PassKind};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::BlurEdgeMode;
use crate::color::{WorkingColor, WorkingPixel};
use crate::geometry::{PixelExtent, PixelRect, RoundedRect};
use crate::paint::Paint;
use crate::scalar::{PositiveScalar, UnitInterval};
use crate::scene::{BackdropBlur, FrameSession, Group, GroupLayer, LeafDraft};

fn sharp(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::sharp(PixelRect::from_edges(
        min_x, min_y, max_x, max_y,
    )?))
}

fn plan_of(build: impl FnOnce(&mut LeafDraft)) -> Result<ExecutionPlan, DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(64, 64)?);
    draft.draw(build);
    FramePlanner::default().plan(draft.finish_borrowed())
}

fn pixel(red: u8, green: u8, blue: u8, alpha: u8) -> WorkingPixel {
    WorkingColor::from_srgb_u8(red, green, blue, alpha).to_premultiplied()
}

fn zero_opacity_keeps_every_destination(blend: BlendMode) -> bool {
    let samples = [
        pixel(0, 0, 0, 0),
        pixel(240, 30, 60, 255),
        pixel(20, 180, 220, 128),
        pixel(255, 255, 255, 12),
    ];
    samples.iter().all(|&layer| {
        samples.iter().all(|&below| {
            GroupLayer::Isolated.composite(blend, UnitInterval::ZERO, layer, below) == below
        })
    })
}

fn frosted_veil(blend: BlendMode) -> Result<impl FnOnce(&mut LeafDraft), DrawError> {
    let veil = BackdropBlur {
        region: sharp(0.0, 0.0, 64.0, 64.0)?,
        sigma: PositiveScalar::new(6.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(250, 250, 255, 90)),
    };
    let hidden = Group {
        blend,
        ..Group::with_opacity(UnitInterval::ZERO)
    };
    let caret = sharp(30.0, 20.0, 32.0, 40.0)?;
    Ok(move |leaf: &mut LeafDraft| {
        leaf.grouped(hidden, |grouped| {
            grouped.backdrop_blur(veil);
            grouped.fill_rounded_rect(
                caret,
                Paint::solid(WorkingColor::from_srgb_u8(255, 255, 255, 255)),
            );
        });
    })
}

#[test]
fn a_zero_opacity_group_plans_nothing_exactly_when_its_blend_keeps_every_destination()
-> Result<(), DrawError> {
    let nothing = plan_of(|_leaf| {})?;
    for blend in BlendMode::ALL {
        let plan = plan_of(frosted_veil(blend)?)?;
        let blurs = (plan.passes().iter())
            .filter(|pass| matches!(pass, PassKind::BackdropBlur(_)))
            .count();
        if zero_opacity_keeps_every_destination(blend) {
            assert_eq!(plan, nothing, "{blend:?}");
        } else {
            assert_eq!(plan.metrics().offscreen_targets, 1, "{blend:?}");
            assert_eq!(blurs, 1, "{blend:?}");
        }
    }
    Ok(())
}

#[test]
fn a_hidden_group_runs_its_recording_and_keeps_none_of_it() -> Result<(), DrawError> {
    let mut recorded = false;
    let plan = plan_of(|leaf| {
        leaf.grouped(Group::with_opacity(UnitInterval::ZERO), |grouped| {
            recorded = true;
            grouped.fill_rounded_rect(
                RoundedRect::sharp(PixelRect::pixel(1, 1)),
                Paint::solid(WorkingColor::from_srgb_u8(1, 2, 3, 255)),
            );
        });
    })?;
    assert!(recorded);
    assert_eq!(plan, plan_of(|_leaf| {})?);
    Ok(())
}

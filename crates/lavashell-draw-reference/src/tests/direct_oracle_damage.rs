// SPDX-License-Identifier: GPL-3.0-only
use super::{ReferenceTestFailure, rect, rounded};
use crate::{ReferenceBackend, ReferencePrecision};
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, CornerRadii, FrameSession, HostTarget, OutputColorSpace, Paint,
    PixelExtent, PixelRect, PositiveScalar, ReadbackRequest, WorkingColor,
};

fn evaluate_card_under_a_backdrop(
    oracle: &mut ReferenceBackend,
    target: &mut HostTarget,
    shade: u8,
    damage: Option<PixelRect>,
) -> Result<(), ReferenceTestFailure> {
    let card = rounded([12.0, 12.0, 16.0, 16.0], CornerRadii::uniform(0.0)?)?;
    let frost = BackdropBlur {
        region: rounded([0.0, 0.0, 32.0, 32.0], CornerRadii::uniform(0.0)?)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let mut session = FrameSession::default();
    let mut draft = session.begin(target.extent());
    draft.clear(WorkingColor::from_srgb_u8(30, 90, 200, 255));
    if let Some(damage) = damage {
        draft.set_damage(damage);
    }
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(
            card,
            Paint::solid(WorkingColor::from_srgb_u8(shade, 200, 40, 255)),
        );
        leaf.backdrop_blur(frost);
    });
    let _oracle_frame =
        oracle.evaluate_direct_oracle(target, draft.finish_borrowed(), ReadbackRequest::None)?;
    Ok(())
}

#[test]
fn the_direct_oracle_stores_a_damage_under_a_backdrop_grown_as_far_as_the_backdrop_spreads_it()
-> Result<(), ReferenceTestFailure> {
    let extent = PixelExtent::new(32, 32)?;
    let mut oracle = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut redrawn = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    evaluate_card_under_a_backdrop(&mut oracle, &mut redrawn, 240, None)?;
    let card = rect(12.0, 12.0, 16.0, 16.0)?;
    evaluate_card_under_a_backdrop(&mut oracle, &mut redrawn, 20, Some(card))?;
    let mut fresh = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    evaluate_card_under_a_backdrop(&mut oracle, &mut fresh, 20, None)?;
    assert_eq!(redrawn.working(), fresh.working());
    Ok(())
}

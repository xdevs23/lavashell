// SPDX-License-Identifier: GPL-3.0-only
use super::ReferenceTestFailure;
use super::backdrops_in_groups::{card_then_backdrop, painted};
use lavashell_draw::{BlendMode, Group, GroupLayer, UnitInterval, WorkingPixel};

#[test]
fn a_zero_opacity_group_composites_a_transparent_layer_over_what_lies_below_under_every_blend()
-> Result<(), ReferenceTestFailure> {
    let below = painted(|_| {})?;
    for blend in BlendMode::ALL {
        let held = card_then_backdrop()?;
        let hidden = Group {
            blend,
            ..Group::with_opacity(UnitInterval::ZERO)
        };
        let seen = painted(|leaf| leaf.grouped(hidden, held))?;
        for (seen, below) in seen.pixels().iter().zip(below.pixels()) {
            let expected = GroupLayer::Isolated.composite(
                blend,
                UnitInterval::ZERO,
                WorkingPixel::TRANSPARENT,
                *below,
            );
            assert_eq!(*seen, expected, "{blend:?}");
        }
    }
    Ok(())
}

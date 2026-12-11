// SPDX-License-Identifier: GPL-3.0-only
use super::{gradient, solid};
use crate::error::GpuDrawError;
use crate::packing::test_support::pack_specialized;
use lavashell_draw::{
    Clip, ClipShape, ClipSide, CornerRadii, PixelRect, RetainedLeaf, RoundedRect,
};
use lavashell_draw_shaders::MenuGroup;
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};

#[test]
fn sharp_rect_matching_or_enclosing_rounded_clip_promotes_to_split_axis_rounded_rect()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card_clip = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let sharp_same = RoundedRect::sharp(card_rect);
    let sharp_oversized = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 300.0, 200.0)?);
    let fractional_rect = PixelRect::from_edges(240.5, 20.25, 420.5, 140.75)?;
    let fractional_clip = RoundedRect::new(fractional_rect, CornerRadii::uniform(14.0)?);
    let fractional_sharp = RoundedRect::sharp(fractional_rect);
    let grad = gradient()?;

    let packed = pack_specialized(512, |leaf| {
        leaf.clipped(card_clip, |inside| {
            inside.fill_rounded_rect(sharp_same, solid());
            inside.fill_rounded_rect(sharp_oversized, grad);
        });
        leaf.clipped(fractional_clip, |inside| {
            inside.fill_rounded_rect(fractional_sharp, solid());
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::Rects.group()]
    );
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    for (index, (_group, instances)) in packed.runs.iter().enumerate() {
        let interior = instances
            .iter()
            .filter(|instance| {
                instance.shape[0] == ShapeKind::Rect.code() && instance.shape[2] == 1
            })
            .count();
        let rim = instances
            .iter()
            .filter(|instance| instance.shape[0] == ShapeKind::AxisRoundedRect.code())
            .count();
        let min_interior = if index == 0 { 6 } else { 3 };
        let min_rim = if index == 0 { 8 } else { 4 };
        assert!(
            interior >= min_interior,
            "run {index} expected interior rect split"
        );
        assert!(rim >= min_rim, "run {index} expected axis rounded rect rim");
        assert_eq!(interior + rim, instances.len());
        if index == 1 {
            assert!(
                instances
                    .iter()
                    .all(|instance| instance.paint[0] == BrushKind::Ramp.code())
            );
        }
    }
    Ok(())
}

#[test]
fn sharp_rect_under_nested_enclosing_clips_and_retained_placement_clip_routes_to_rects()
-> Result<(), GpuDrawError> {
    let outer = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 240.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(30.0, 30.0, 210.0, 150.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let sharp = RoundedRect::sharp(PixelRect::from_edges(30.0, 30.0, 210.0, 150.0)?);
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.clipped(inner, |inside| {
            inside.fill_rounded_rect(sharp, solid());
        });
    })?;
    let packed = pack_specialized(256, |draft| {
        draft.clipped(outer, |inside| {
            inside.place_retained(&leaf);
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    assert!(
        packed.runs[0]
            .1
            .iter()
            .any(|instance| instance.shape[0] == ShapeKind::AxisRoundedRect.code())
    );
    Ok(())
}

#[test]
fn centered_band_under_concentric_rounded_clip_promotes_to_axis_band_in_rects()
-> Result<(), GpuDrawError> {
    let clip = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 240.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let outer = RoundedRect::new(
        PixelRect::from_edges(38.0, 38.0, 242.0, 182.0)?,
        CornerRadii::uniform(22.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(42.0, 42.0, 238.0, 178.0)?,
        CornerRadii::uniform(18.0)?,
    );
    let packed = pack_specialized(512, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_band(outer, inner, solid());
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    assert!(
        packed.runs[0]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::AxisBand.code())
    );
    Ok(())
}

#[test]
fn sharp_rect_with_outside_cutout_clip_stays_in_clipped() -> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card_clip = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let cutout = Clip {
        shape: ClipShape::RoundedRect(RoundedRect::new(
            PixelRect::from_edges(80.0, 60.0, 140.0, 100.0)?,
            CornerRadii::uniform(8.0)?,
        )),
        side: ClipSide::Outside,
    };
    let packed = pack_specialized(256, |leaf| {
        leaf.clipped(card_clip, |inside| {
            inside.clipped(cutout, |around| {
                around.fill_rounded_rect(RoundedRect::sharp(card_rect), solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Clipped.group()]);
    Ok(())
}

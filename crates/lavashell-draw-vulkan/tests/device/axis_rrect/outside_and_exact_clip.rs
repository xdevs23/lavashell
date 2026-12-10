// SPDX-License-Identifier: GPL-3.0-only
use super::gradient;
use crate::glyphs::{Line, ink};
use crate::parity::solid;
use crate::{
    VulkanTestFailure, on_target, parity_on_target, parity_with_reference, record, rect, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, Clip, ClipShape, ClipSide, CornerRadii, CornerRadius, DrawError, FillRule,
    FrameSession, GlyphMaskKind, PathCommand, PathContour, PathData, PixelExtent, PositiveScalar,
    RetainedLeaf, RoundedRect, RoundedShadow, ShadowInterior, VectorPoint, WorkingColor,
};
use std::sync::Arc;

fn diamond(bounds: [f64; 4]) -> Result<Arc<PathData>, DrawError> {
    let [left, top, right, bottom] = bounds;
    let mid_x = f64::midpoint(left, right);
    let mid_y = f64::midpoint(top, bottom);
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(VectorPoint::new(mid_x, top)?),
            PathCommand::LineTo(VectorPoint::new(right, mid_y)?),
            PathCommand::LineTo(VectorPoint::new(mid_x, bottom)?),
            PathCommand::LineTo(VectorPoint::new(left, mid_y)?),
            PathCommand::Close,
        ],
    )])))
}

#[test]
fn outside_clipped_drop_shadow_matches_reference() -> Result<(), VulkanTestFailure> {
    let card = RoundedRect::new(
        rect(44.25, 36.5, 136.75, 96.25)?,
        CornerRadii::new(
            CornerRadius::elliptical(14.0, 20.0)?,
            CornerRadius::elliptical(22.0, 12.0)?,
            CornerRadius::elliptical(16.0, 16.0)?,
            CornerRadius::elliptical(0.0, 0.0)?,
        ),
    );
    let cached_shadow = RoundedShadow {
        caster: RoundedRect::new(rect(44.25, 44.5, 136.75, 104.25)?, card.radii),
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(255, 245, 225, 200),
        interior: ShadowInterior::Drawn,
    };
    let uncached_shadow = RoundedShadow {
        caster: RoundedRect::new(rect(48.25, 40.5, 140.75, 100.25)?, card.radii),
        sigma: PositiveScalar::new(2.0)?,
        color: WorkingColor::from_srgb_u8(120, 200, 255, 200),
        interior: ShadowInterior::Drawn,
    };
    let outside = Clip {
        shape: ClipShape::RoundedRect(card),
        side: ClipSide::Outside,
    };
    let sharp_clip = RoundedRect::sharp(rect(12.5, 10.25, 178.75, 142.5)?);
    let unenclosed_clip = rounded([32.0, 24.0, 152.0, 118.0], 28.0)?;
    let turn = AffineTransform::translation(90.0, 68.0)?
        .concat(AffineTransform::rotation(0.25)?)?
        .concat(AffineTransform::translation(-90.0, -68.0)?)?;
    let unrotate = turn.inverse()?;

    let mut session = FrameSession::default();
    let cached_scene = record(&mut session, PixelExtent::new(192, 160)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(sharp_clip, |sharp| {
                sharp.clipped(outside.clone(), |clipped| {
                    clipped.rounded_shadow(cached_shadow);
                    clipped.rounded_shadow(uncached_shadow);
                });
            });
        });
    });
    parity_with_reference(cached_scene)?.assert_within_bounds("outside clipped drop shadow");

    let mut fallback_session = FrameSession::default();
    let fallback_scene = record(
        &mut fallback_session,
        PixelExtent::new(192, 160)?,
        |draft| {
            draft.draw(|leaf| {
                leaf.clipped(unenclosed_clip, |inside| {
                    inside.clipped(outside.clone(), |clipped| {
                        clipped.rounded_shadow(cached_shadow);
                    });
                });
                leaf.transformed(turn, |turned| {
                    turned.clipped(outside, |clipped| {
                        clipped.transformed(unrotate, |upright| {
                            upright.rounded_shadow(cached_shadow);
                        });
                    });
                });
            });
        },
    );
    parity_with_reference(fallback_scene)?
        .assert_within_bounds("outside clipped drop shadow fallbacks");
    Ok(())
}

#[test]
fn exact_rounded_clip_containment_matches_reference() -> Result<(), VulkanTestFailure> {
    let tile = rounded([8.0, 8.0, 64.0, 64.0], 16.0)?;
    let contained_icon = diamond([23.0, 23.0, 49.0, 49.0])?;
    let protruding_icon = diamond([11.0, 11.0, 61.0, 61.0])?;
    let pill = rounded([74.0, 10.0, 146.0, 30.0], 8.0)?;
    let pill_text = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..3, [81.0, 15.0]).run()?;
    let matching_pill = rounded([74.0, 38.0, 146.0, 66.0], 12.0)?;
    let matching_inner = rounded([78.0, 42.0, 142.0, 62.0], 8.0)?;
    let grad_chip = rounded([8.0, 74.0, 76.0, 118.0], 14.0)?;
    let protruding_tile = rounded([84.0, 74.0, 148.0, 118.0], 16.0)?;
    let protruding_box = RoundedRect::sharp(rect(86.0, 76.0, 146.0, 116.0)?);
    let smaller_radius = rounded([84.0, 74.0, 148.0, 118.0], 6.0)?;
    let grad = gradient(156.0)?;

    let mut session = FrameSession::default();
    let local_scene = record(&mut session, PixelExtent::new(160, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(tile, |inside| {
                inside.fill_path(
                    Arc::clone(&contained_icon),
                    FillRule::NonZero,
                    solid(240, 210, 70, 255),
                );
                inside.fill_path(
                    Arc::clone(&protruding_icon),
                    FillRule::NonZero,
                    solid(90, 190, 250, 140),
                );
            });
            leaf.clipped(pill, |inside| {
                inside.draw_glyphs(Arc::clone(&pill_text), ink());
            });
            leaf.clipped(matching_pill, |inside| {
                inside.fill_rounded_rect(matching_pill, solid(60, 140, 230, 240));
                inside.fill_band(matching_pill, matching_inner, solid(250, 240, 200, 220));
            });
            leaf.clipped(grad_chip, |inside| {
                inside.fill_rounded_rect(grad_chip, grad.clone());
            });
            leaf.clipped(protruding_tile, |inside| {
                inside.fill_rounded_rect(smaller_radius, solid(220, 90, 120, 230));
                inside.fill_rounded_rect(protruding_box, solid(100, 230, 150, 140));
            });
        });
    });
    parity_with_reference(local_scene)?.assert_within_bounds("exact rounded clip containment");

    let local_pill = rounded([0.0, 0.0, 72.0, 28.0], 12.0)?;
    let local_inner = rounded([4.0, 4.0, 68.0, 24.0], 8.0)?;
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(local_pill, grad);
        recorded.fill_band(local_pill, local_inner, solid(255, 235, 190, 230));
    })?;
    let extent = PixelExtent::new(128, 96)?;
    let placement_clip = rounded([24.0, 24.0, 96.0, 52.0], 12.0)?;
    with_test_device(|test_device| {
        on_target(test_device, extent, |test_device, target| {
            for (name, [dx, dy]) in [
                ("exact placement match", [24.0, 24.0]),
                ("shifted protruding placement", [27.0, 24.0]),
                ("exact placement restored", [24.0, 24.0]),
            ] {
                let shift = AffineTransform::translation(dx, dy)?;
                let mut retained_session = FrameSession::default();
                let scene = record(&mut retained_session, extent, |draft| {
                    draft.draw(|root| {
                        root.clipped(placement_clip, |clipped| {
                            clipped.transformed(shift, |at| at.place_retained(&leaf));
                        });
                    });
                });
                parity_on_target(test_device, target, scene)?.assert_within_bounds(name);
            }
            Ok(())
        })
    })
}

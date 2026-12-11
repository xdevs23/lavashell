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

#[test]
fn promoted_clipped_sharp_rects_bands_and_split_folded_blurs_match_reference()
-> Result<(), VulkanTestFailure> {
    use lavashell_draw::{BackdropBlur, BlurEdgeMode};

    let card = rounded([10.0, 10.0, 96.0, 62.0], 14.0)?;
    let card_sharp = RoundedRect::sharp(rect(10.0, 10.0, 96.0, 62.0)?);
    let oversized_clip = rounded([108.0, 10.0, 184.0, 62.0], 16.0)?;
    let oversized_sharp = RoundedRect::sharp(rect(96.0, 2.0, 196.0, 74.0)?);
    let frac_rect = rect(10.5, 72.25, 96.5, 118.75)?;
    let frac_clip = RoundedRect::new(frac_rect, CornerRadii::uniform(12.0)?);
    let frac_sharp = RoundedRect::sharp(frac_rect);
    let band_clip = rounded([108.0, 72.0, 184.0, 118.0], 14.0)?;
    let band_outer = rounded([106.0, 70.0, 186.0, 120.0], 16.0)?;
    let band_inner = rounded([110.0, 74.0, 182.0, 116.0], 12.0)?;
    let grad = gradient(192.0)?;

    let mut clip_session = FrameSession::default();
    let clip_scene = record(&mut clip_session, PixelExtent::new(196, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(card, |inside| {
                inside.fill_rounded_rect(card_sharp, solid(70, 150, 230, 240));
            });
            leaf.clipped(oversized_clip, |inside| {
                inside.fill_rounded_rect(oversized_sharp, grad);
            });
            leaf.clipped(frac_clip, |inside| {
                inside.fill_rounded_rect(frac_sharp, solid(230, 140, 80, 220));
            });
            leaf.clipped(band_clip, |inside| {
                inside.fill_band(band_outer, band_inner, solid(240, 230, 120, 235));
            });
        });
    });
    parity_with_reference(clip_scene)?
        .assert_within_bounds("promoted clipped sharp rects and bands");

    let bg = RoundedRect::sharp(rect(0.0, 0.0, 160.0, 256.0)?);
    let stripe = RoundedRect::sharp(rect(0.0, 0.0, 80.0, 256.0)?);
    let top_header = rounded([8.0, 8.0, 152.0, 64.0], 12.0)?;
    let header_foreground = rounded([20.0, 20.0, 76.0, 48.0], 8.0)?;
    let dock_shadow = RoundedShadow {
        caster: rounded([12.0, 196.0, 148.0, 246.0], 14.0)?,
        sigma: PositiveScalar::new(10.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 170),
        interior: ShadowInterior::Cut,
    };
    let bottom_dock = rounded([12.0, 196.0, 148.0, 246.0], 14.0)?;
    let dock_foreground = rounded([28.0, 208.0, 72.0, 234.0], 6.0)?;
    let sigma = PositiveScalar::new(6.0)?;

    let mut blur_session = FrameSession::default();
    let blur_scene = record(&mut blur_session, PixelExtent::new(160, 256)?, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(bg, solid(35, 55, 90, 255));
            leaf.fill_rounded_rect(stripe, solid(190, 80, 60, 255));
            leaf.backdrop_blur(BackdropBlur {
                region: top_header,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 45)),
            });
            leaf.fill_rounded_rect(header_foreground, solid(240, 235, 210, 230));
            leaf.rounded_shadow(dock_shadow);
            leaf.backdrop_blur(BackdropBlur {
                region: bottom_dock,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(20, 30, 50, 70)),
            });
            leaf.fill_rounded_rect(dock_foreground, solid(250, 200, 80, 240));
        });
    });
    parity_with_reference(blur_scene)?.assert_within_bounds("split and folded dual backdrop blurs");
    Ok(())
}

#[test]
fn classified_clipped_rrects_bands_and_interpolated_masks_match_reference()
-> Result<(), VulkanTestFailure> {
    let outer_clip = rounded([10.0, 10.0, 186.0, 150.0], 22.0)?;
    let inner_clip = rounded([18.5, 16.25, 178.5, 144.75], 16.0)?;
    let shifted_card = rounded([26.0, 24.0, 200.0, 164.0], 14.0)?;
    let tighter_card = rounded([10.0, 10.0, 96.0, 80.0], 8.0)?;
    let header = RoundedRect::sharp(rect(10.0, 10.0, 186.0, 44.0)?);
    let band_outer = rounded([10.0, 74.0, 140.0, 150.0], 16.0)?;
    let band_inner = rounded([16.0, 80.0, 134.0, 144.0], 10.0)?;
    let grad = gradient(196.0)?;
    let shadow = RoundedShadow {
        caster: rounded([40.0, 48.0, 148.0, 114.0], 14.0)?,
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(15, 20, 35, 190),
        interior: ShadowInterior::Cut,
    };
    let drawn_shadow = RoundedShadow {
        caster: rounded([64.0, 20.0, 168.0, 86.0], 12.0)?,
        sigma: PositiveScalar::new(18.0)?,
        color: WorkingColor::from_srgb_u8(20, 45, 80, 175),
        interior: ShadowInterior::Drawn,
    };

    let mut rrect_session = FrameSession::default();
    let rrect_scene = record(&mut rrect_session, PixelExtent::new(196, 160)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(outer_clip, |inside| {
                inside.fill_rounded_rect(shifted_card, grad.clone());
                inside.fill_rounded_rect(header, solid(235, 160, 70, 210));
                inside.clipped(inner_clip, |nested| {
                    nested.fill_rounded_rect(tighter_card, solid(80, 175, 240, 220));
                });
            });
        });
    });
    parity_with_reference(rrect_scene)?.assert_within_bounds("classified clipped rrects");

    let mut band_session = FrameSession::default();
    let band_scene = record(&mut band_session, PixelExtent::new(196, 160)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(outer_clip, |inside| {
                inside.fill_band(band_outer, band_inner, solid(240, 235, 140, 230));
            });
        });
    });
    parity_with_reference(band_scene)?.assert_within_bounds("classified clipped band");

    let mut mask_session = FrameSession::default();
    let mask_scene = record(&mut mask_session, PixelExtent::new(196, 160)?, |draft| {
        draft.draw(|leaf| {
            leaf.rounded_shadow(drawn_shadow);
            leaf.rounded_shadow(shadow);
        });
    });
    parity_with_reference(mask_scene)?.assert_within_bounds("interpolated bilinear masks");
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::glyphs::{Line, ink};
use super::images::{brush, patterned_image};
use super::programs::{ProgramInput, ProgramsByInput};
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, DrawError, FillRule, FrameSession, GlyphMaskKind,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, Group, ImageSampling,
    InterpolationSpace, Paint, PathCommand, PathContour, PathData, PixelExtent, PositiveScalar,
    RetainedLeaf, RoundedShadow, ShadowInterior, UnitInterval, VectorPoint, WorkingColor,
};
use std::sync::Arc;

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

fn gradient() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(250, 90, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(40.0, 30.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn star() -> Result<Arc<PathData>, DrawError> {
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(VectorPoint::new(0.0, 12.0)?),
            PathCommand::LineTo(VectorPoint::new(16.0, 4.0)?),
            PathCommand::QuadTo(VectorPoint::new(20.0, 18.0)?, VectorPoint::new(4.0, 6.0)?),
            PathCommand::LineTo(VectorPoint::new(12.0, 18.0)?),
            PathCommand::Close,
        ],
    )])))
}

#[test]
fn vulkan_draws_nested_retained_leaves_placed_twice_at_fractional_offsets_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let programs = ProgramsByInput::new()?;
    let image = patterned_image(9, 7)?;
    let (picture, thumbnail) = (
        brush(&image, rect(22.3, 2.6, 38.1, 14.2)?, ImageSampling::Linear),
        brush(&image, rect(1.0, 12.0, 9.0, 18.0)?, ImageSampling::Nearest),
    );
    let line = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..2, [12.3, 14.6]).run()?;
    let dimmed = rounded([1.6, 20.2, 12.4, 28.6], 2.0)?;
    let (card, ring, hole) = (
        rounded([0.0, 0.0, 40.0, 30.0], 5.0)?,
        rounded([2.0, 2.0, 18.0, 14.0], 4.0)?,
        rounded([5.0, 5.0, 15.0, 11.0], 2.0)?,
    );
    let (inner_clip, turn) = (
        rounded([2.0, 14.0, 26.0, 28.0], 6.0)?,
        AffineTransform::translation(8.0, 12.0)?.concat(AffineTransform::rotation(0.6)?)?,
    );
    let frosted = BackdropBlur {
        region: rounded([20.0, 16.0, 38.0, 28.0], 3.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 50)),
    };
    let shadow = RoundedShadow {
        caster: rounded([1.0, 1.0, 11.0, 9.0], 3.0)?,
        sigma: PositiveScalar::new(1.5)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 150),
        interior: ShadowInterior::Cut,
    };
    let translucent = Group::with_opacity(UnitInterval::new(0.7)?);
    let (fill, star) = (gradient()?, star()?);
    let mut session = FrameSession::default();
    let badge = RetainedLeaf::record(|leaf| {
        leaf.rounded_shadow(shadow);
        leaf.draw_glyphs(Arc::clone(&line), ink());
        programs.run(leaf, dimmed, ProgramInput::Coverage);
        leaf.draw_image(thumbnail.clone());
    })?;
    let lenses = (ProgramInput::ALL.into_iter().zip(0_u32..))
        .map(|(input, column)| {
            let left = 2.0 + f64::from(column) * 7.0;
            Ok((input, rounded([left, 31.0, left + 6.0, 37.0], 2.0)?))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let badge_at = AffineTransform::translation(24.5, 1.25)?;
    let card_leaf = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(card, fill.clone());
        leaf.fill_band(ring, hole, solid(240, 200, 60, 230));
        leaf.grouped(translucent.clone(), |group| {
            group.clipped(inner_clip, |clipped| {
                clipped.transformed(turn, |turned| {
                    turned.fill_path(
                        Arc::clone(&star),
                        FillRule::EvenOdd,
                        solid(30, 60, 200, 210),
                    );
                });
            });
            group.draw_image(picture.clone());
        });
        leaf.backdrop_blur(frosted);
        for (input, region) in &lenses {
            programs.run(leaf, *region, *input);
        }
        leaf.transformed(badge_at, |inner| {
            inner.place_retained(&badge);
        });
    })?;
    let outer_clip = rounded([3.0, 2.5, 50.5, 47.0], 9.0)?;
    let (tilted, upright) = (
        AffineTransform::translation(6.375, 4.625)?.concat(AffineTransform::rotation(0.2)?)?,
        AffineTransform::translation(52.75, 20.5)?,
    );
    let stripe = rounded([0.0, 10.0, 96.0, 24.0], 0.0)?;
    let scene = record(&mut session, PixelExtent::new(96, 64)?, |draft| {
        draft.draw(|frame| {
            frame.fill_rounded_rect(stripe, solid(200, 60, 120, 255));
            frame.clipped(outer_clip, |clipped| {
                clipped.transformed(tilted, |placed| placed.place_retained(&card_leaf));
            });
            frame.transformed(upright, |placed| placed.place_retained(&card_leaf));
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("retained leaves");
    Ok(())
}

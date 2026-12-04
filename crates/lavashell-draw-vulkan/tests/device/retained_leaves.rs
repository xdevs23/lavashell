// SPDX-License-Identifier: GPL-3.0-only
use super::glyphs::{Line, ink};
use super::images::{brush, patterned_image};
use super::parity::rectangle_contour;
use super::programs::{ProgramInput, ProgramsByInput};
use super::{
    VulkanTestFailure, on_target, parity_on_target, parity_with_reference, record, rect, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlendMode, BlurEdgeMode, Clip, ClipShape, ClipSide, DrawError,
    FillRule, FrameSession, GlyphMaskKind, GradientExtend, GradientKind, GradientSpec,
    GradientStop, GradientStops, Group, ImageSampling, InterpolationSpace, LeafDraft, Paint,
    PathCommand, PathContour, PathData, PixelExtent, PositiveScalar, RetainedLeaf, RoundedRect,
    RoundedShadow, ShadowInterior, UnitInterval, VectorPoint, WorkingColor,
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

fn window_shapes() -> Result<[(&'static str, Clip); 2], DrawError> {
    let notched = PathData::from_contours(vec![
        rectangle_contour([1.0, 1.0, 95.0, 71.0])?,
        rectangle_contour([72.0, 50.0, 90.0, 66.0])?,
    ]);
    let path = Clip {
        shape: ClipShape::Path {
            path: Arc::new(notched),
            rule: FillRule::EvenOdd,
        },
        side: ClipSide::Inside,
    };
    Ok([
        ("path", path),
        ("rounded", rounded([1.0, 1.0, 95.0, 71.0], 12.0)?.into()),
    ])
}

fn translucent_icon() -> Result<RetainedLeaf, DrawError> {
    let overlapping = [
        rounded([0.0, 0.0, 22.0, 16.0], 3.0)?,
        rounded([8.0, 4.0, 30.0, 20.0], 3.0)?,
    ];
    let translucent = Group::with_opacity(UnitInterval::new(0.62)?);
    RetainedLeaf::record(|leaf| {
        leaf.grouped(translucent, |icon| {
            for shape in overlapping {
                icon.fill_rounded_rect(shape, solid(250, 250, 250, 255));
            }
        });
    })
}

fn inset_shadow() -> Result<RetainedLeaf, DrawError> {
    let (well, cast) = (
        rounded([0.0, 0.0, 34.0, 20.0], 6.0)?,
        rounded([3.0, 3.0, 37.0, 23.0], 6.0)?,
    );
    let cut = Group {
        blend: BlendMode::DstOut,
        blur: Some(PositiveScalar::new(2.5)?),
        ..Group::with_opacity(UnitInterval::ONE)
    };
    RetainedLeaf::record(|leaf| {
        leaf.clipped(well, |inside| {
            inside.grouped(Group::with_opacity(UnitInterval::ONE), |shadowed| {
                shadowed.fill_rounded_rect(well, solid(0, 0, 0, 170));
                shadowed.grouped(cut, |cut| {
                    cut.fill_rounded_rect(cast, solid(0, 0, 0, 255));
                });
            });
        });
    })
}

fn frosted_pane() -> Result<RetainedLeaf, DrawError> {
    let frosted = BackdropBlur {
        region: rounded([0.0, 0.0, 30.0, 12.0], 4.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 40)),
    };
    RetainedLeaf::record(|leaf| leaf.backdrop_blur(frosted))
}

struct ShapedWindow {
    backdrop: RetainedLeaf,
    scrolled_text: RetainedLeaf,
    scrolled_badge: RetainedLeaf,
    icon: RetainedLeaf,
    shadow: RetainedLeaf,
    pane: RetainedLeaf,
    scroll_area: RoundedRect,
    badge_area: RoundedRect,
    scrolled_by: AffineTransform,
    icon_at: AffineTransform,
    shadow_at: AffineTransform,
    pane_at: AffineTransform,
}

impl ShapedWindow {
    fn new() -> Result<Self, VulkanTestFailure> {
        let background = rounded([0.0, 0.0, 96.0, 72.0], 0.0)?;
        let line = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [2.3, 10.6]).run()?;
        let badge = rounded([0.0, 0.0, 60.0, 14.0], 2.0)?;
        let fill = gradient()?;
        let placed = AffineTransform::translation;
        Ok(Self {
            backdrop: RetainedLeaf::record(|leaf| {
                leaf.fill_rounded_rect(background, solid(30, 34, 46, 255));
            })?,
            scrolled_text: RetainedLeaf::record(|leaf| leaf.draw_glyphs(Arc::clone(&line), ink()))?,
            scrolled_badge: RetainedLeaf::record(|leaf| leaf.fill_rounded_rect(badge, fill))?,
            icon: translucent_icon()?,
            shadow: inset_shadow()?,
            pane: frosted_pane()?,
            scroll_area: rounded([8.0, 6.0, 88.0, 22.0], 0.0)?,
            badge_area: rounded([30.0, 8.0, 70.0, 20.0], 4.0)?,
            scrolled_by: placed(-6.5, 8.0)?,
            icon_at: placed(10.0, 28.0)?,
            shadow_at: placed(48.0, 28.0)?,
            pane_at: placed(8.0, 54.0)?,
        })
    }

    fn draw(&self, frame: &mut LeafDraft, shape: Clip) {
        frame.clipped(shape, |window| {
            window.place_retained(&self.backdrop);
            window.clipped(self.scroll_area, |scroll| {
                scroll.transformed(self.scrolled_by, |scrolled| {
                    scrolled.place_retained(&self.scrolled_text);
                    scrolled.clipped(self.badge_area, |inner| {
                        inner.place_retained(&self.scrolled_badge);
                    });
                });
            });
            window.transformed(self.icon_at, |at| at.place_retained(&self.icon));
            window.transformed(self.shadow_at, |at| at.place_retained(&self.shadow));
            window.transformed(self.pane_at, |at| at.place_retained(&self.pane));
        });
    }
}

#[test]
fn vulkan_composites_layers_after_clips_that_only_leaf_placements_read_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let window = ShapedWindow::new()?;
    let mut session = FrameSession::default();
    for (name, shape) in window_shapes()? {
        let scene = record(&mut session, PixelExtent::new(96, 72)?, |draft| {
            draft.draw(|frame| window.draw(frame, shape));
        });
        parity_with_reference(scene)?.assert_within_bounds(&format!("{name} window shape"));
    }
    Ok(())
}

#[test]
fn vulkan_draws_kept_leaves_like_the_reference_while_earlier_frame_words_move_their_header_clips()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(96, 72)?;
    let window = ShapedWindow::new()?;
    let (star, fill) = (star()?, gradient()?);
    let stars = (0..4_u32)
        .map(|column| AffineTransform::translation(2.5 + 23.0 * f64::from(column), 3.25))
        .collect::<Result<Vec<_>, DrawError>>()?;
    let starred_frames = [0, 4, 1, 3, 0];
    for (name, shape) in window_shapes()? {
        let mut session = FrameSession::default();
        let parities = with_test_device(|test_device| {
            on_target(test_device, extent, |test_device, target| {
                (starred_frames.iter())
                    .map(|&starred| {
                        let scene = record(&mut session, extent, |draft| {
                            draft.draw(|frame| {
                                for &at in &stars[..starred] {
                                    frame.transformed(at, |star_at| {
                                        star_at.fill_path(
                                            Arc::clone(&star),
                                            FillRule::NonZero,
                                            fill.clone(),
                                        );
                                    });
                                }
                                window.draw(frame, shape.clone());
                            });
                        });
                        parity_on_target(test_device, target, scene)
                    })
                    .collect::<Result<Vec<_>, VulkanTestFailure>>()
            })
        })?;
        for (frame, (starred, parity)) in starred_frames.iter().zip(parities).enumerate() {
            parity.assert_within_bounds(&format!(
                "{name} window shape, frame {frame} after {starred} stars"
            ));
        }
    }
    Ok(())
}

#[test]
fn vulkan_draws_a_kept_leaf_moved_to_another_sharp_clip_inside_that_clip_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(96, 72)?;
    let panel = Arc::new(PathData::from_contours(vec![rectangle_contour([
        2.0, 2.0, 94.0, 70.0,
    ])?]));
    let card = RetainedLeaf::record(|leaf| {
        leaf.fill_path(panel, FillRule::NonZero, solid(250, 160, 40, 255));
    })?;
    let clips = [rect(4.0, 4.0, 40.0, 30.0)?, rect(50.0, 36.0, 90.0, 68.0)?];
    let mut session = FrameSession::default();
    let parities = with_test_device(|test_device| {
        on_target(test_device, extent, |test_device, target| {
            (clips.iter())
                .map(|&clip| {
                    let scene = record(&mut session, extent, |draft| {
                        draft.draw(|frame| {
                            frame.clipped(clip, |clipped| clipped.place_retained(&card));
                        });
                    });
                    parity_on_target(test_device, target, scene)
                })
                .collect::<Result<Vec<_>, VulkanTestFailure>>()
        })
    })?;
    for (frame, parity) in parities.into_iter().enumerate() {
        parity.assert_within_bounds(&format!("frame {frame} of the kept leaf"));
    }
    Ok(())
}

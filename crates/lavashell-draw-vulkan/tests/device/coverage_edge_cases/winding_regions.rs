// SPDX-License-Identifier: GPL-3.0-only
use super::{circle, circle_contour, polyline, solid};
use crate::{VulkanTestFailure, parity_with_reference, record, rect};
use lavashell_draw::{
    AffineTransform, Clip, ClipShape, ClipSide, CornerRadii, CornerRadius, DrawError, FillRule,
    FrameSession, LeafDraft, PathContour, PathData, PixelExtent, RoundedRect,
};
use std::sync::Arc;

const NESTED_CLIPS: u32 = 34;

fn square(low: f64, high: f64) -> Result<PathContour, DrawError> {
    polyline(&[(low, low), (high, low), (high, high), (low, high)], true)
}

fn reversed_square(low: f64, high: f64) -> Result<PathContour, DrawError> {
    polyline(&[(low, low), (low, high), (high, high), (high, low)], true)
}

fn steps_and_level_turns() -> Result<Arc<PathData>, DrawError> {
    let u_shape = polyline(
        &[
            (4.0, 4.5),
            (90.0, 4.5),
            (90.0, 30.5),
            (70.25, 30.5),
            (70.25, 12.5),
            (20.0, 12.5),
            (20.0, 30.5),
            (4.0, 30.5),
        ],
        true,
    )?;
    let staircase = polyline(
        &[
            (50.0, 40.25),
            (90.0, 40.25),
            (90.0, 60.75),
            (10.0, 60.75),
            (10.0, 55.5),
            (23.0, 55.5),
            (23.0, 50.5),
            (36.0, 50.5),
            (36.0, 45.5),
            (50.0, 45.5),
        ],
        true,
    )?;
    let on_pixel_edges = polyline(
        &[(60.0, 48.0), (70.0, 48.0), (70.0, 58.0), (60.0, 58.0)],
        true,
    )?;
    Ok(Arc::new(PathData::from_contours(vec![
        u_shape,
        staircase,
        on_pixel_edges,
    ])))
}

fn nested_windings() -> Result<Arc<PathData>, DrawError> {
    Ok(Arc::new(PathData::from_contours(vec![
        square(8.5, 247.5)?,
        square(60.25, 196.75)?,
        reversed_square(110.5, 146.5)?,
        circle_contour((128.0, 128.0), 30.3)?,
    ])))
}

fn path_clip(path: &Arc<PathData>, rule: FillRule, side: ClipSide) -> Clip {
    Clip {
        shape: ClipShape::Path {
            path: Arc::clone(path),
            rule,
        },
        side,
    }
}

fn draw_inside_nested_clips(
    leaf: &mut LeafDraft,
    clips: &[RoundedRect],
    draw: &dyn Fn(&mut LeafDraft),
) {
    match clips.split_first() {
        Some((first, rest)) => {
            leaf.clipped(*first, |inner| draw_inside_nested_clips(inner, rest, draw));
        }
        None => draw(leaf),
    }
}

#[test]
fn vulkan_matches_reference_where_an_edge_ends_inside_a_pixel_and_the_outline_turns_level()
-> Result<(), VulkanTestFailure> {
    let path = steps_and_level_turns()?;
    let backdrop = RoundedRect::sharp(rect(2.0, 2.0, 94.0, 62.0)?);
    let mut session = FrameSession::default();
    for rule in FillRule::ALL {
        let scene = record(&mut session, PixelExtent::new(96, 64)?, |draft| {
            draft.draw(|leaf| {
                leaf.fill_path(Arc::clone(&path), rule, solid(240, 90, 70, 230));
                leaf.clipped(path_clip(&path, rule, ClipSide::Outside), |outside| {
                    outside.fill_rounded_rect(backdrop, solid(60, 200, 230, 160));
                });
            });
        });
        parity_with_reference(scene)?
            .assert_within_bounds(&format!("{rule:?} steps and level turns"));
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_tiles_inside_and_outside_nested_contours_and_path_clips()
-> Result<(), VulkanTestFailure> {
    let path = nested_windings()?;
    let face = RoundedRect::new(rect(4.0, 4.0, 252.0, 252.0)?, CornerRadii::uniform(40.0)?);
    let disc = circle((128.0, 128.0), 100.0)?;
    let mut session = FrameSession::default();
    for rule in FillRule::ALL {
        let scene = record(&mut session, PixelExtent::new(256, 256)?, |draft| {
            draft.draw(|leaf| {
                leaf.fill_path(Arc::clone(&path), rule, solid(240, 190, 90, 200));
                leaf.clipped(path_clip(&path, rule, ClipSide::Inside), |inside| {
                    inside.fill_band(face, disc, solid(90, 180, 240, 160));
                });
                leaf.clipped(path_clip(&path, rule, ClipSide::Outside), |outside| {
                    outside.fill_rounded_rect(face, solid(60, 200, 120, 140));
                });
            });
        });
        parity_with_reference(scene)?.assert_within_bounds(&format!("{rule:?} nested contours"));
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_rounded_rects_and_bands_of_mixed_radii_under_clips_and_flips()
-> Result<(), VulkanTestFailure> {
    let corner = CornerRadius::elliptical;
    let mixed = CornerRadii::new(
        corner(30.0, 12.5)?,
        corner(0.0, 0.0)?,
        corner(8.25, 40.0)?,
        CornerRadius::circular(19.5)?,
    );
    let tall_corners = CornerRadii::new(
        corner(4.0, 70.0)?,
        corner(2.0, 1.0)?,
        corner(24.0, 70.0)?,
        corner(0.0, 0.0)?,
    );
    let outer = RoundedRect::new(rect(10.3, 12.6, 150.7, 112.1)?, mixed);
    let inner = RoundedRect::new(rect(16.8, 18.4, 144.2, 105.9)?, tall_corners);
    let clip = RoundedRect::new(rect(24.5, 8.0, 136.25, 118.0)?, CornerRadii::uniform(36.0)?);
    let hole = Clip {
        shape: ClipShape::RoundedRect(circle((80.0, 62.0), 22.4)?),
        side: ClipSide::Outside,
    };
    let flipped =
        AffineTransform::translation(320.0, 0.0)?.concat(AffineTransform::scale(-1.0, 1.0)?)?;
    let turned =
        AffineTransform::translation(80.0, 120.0)?.concat(AffineTransform::rotation(0.4)?)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(320, 256)?, |draft| {
        draft.draw(|leaf| {
            let shapes = |leaf: &mut LeafDraft| {
                leaf.fill_rounded_rect(outer, solid(90, 180, 140, 160));
                leaf.fill_band(outer, inner, solid(240, 240, 255, 220));
                leaf.clipped(clip, |clipped| {
                    clipped.clipped(hole.clone(), |holed| {
                        holed.fill_rounded_rect(inner, solid(240, 120, 60, 200));
                    });
                });
            };
            shapes(leaf);
            leaf.transformed(flipped, shapes);
            leaf.transformed(turned, shapes);
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("mixed radii under clips and flips");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_a_band_under_more_nested_clips_than_bits_of_a_region_mask()
-> Result<(), VulkanTestFailure> {
    let clips = (0..NESTED_CLIPS)
        .map(|depth| {
            let inset = f64::from(depth) * 0.75;
            Ok(RoundedRect::new(
                rect(
                    2.0 + inset,
                    3.0 + inset * 0.5,
                    126.0 - inset * 0.25,
                    125.0 - inset,
                )?,
                CornerRadii::uniform(30.0 - f64::from(depth) * 0.5)?,
            ))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let (outer, inner) = (circle((60.0, 62.0), 54.0)?, circle((66.0, 60.0), 30.5)?);
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
        draft.draw(|leaf| {
            draw_inside_nested_clips(leaf, &clips, &|innermost| {
                innermost.fill_rounded_rect(outer, solid(90, 180, 240, 200));
                innermost.fill_band(outer, inner, solid(240, 90, 70, 230));
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("band under nested clips");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_a_sharp_rect_under_nested_clips_around_the_bits_of_a_region_mask()
-> Result<(), VulkanTestFailure> {
    for nested in NESTED_CLIPS - 3..NESTED_CLIPS {
        let clips = (0..nested)
            .map(|depth| {
                let inset = f64::from(depth) * 0.75;
                Ok(RoundedRect::new(
                    rect(
                        1.5 + inset,
                        2.5 + inset * 0.5,
                        126.5 - inset * 0.25,
                        125.5 - inset,
                    )?,
                    CornerRadii::uniform(28.0 - f64::from(depth) * 0.5)?,
                ))
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let sharp = RoundedRect::new(
            rect(6.25, 9.5, 118.75, 117.125)?,
            CornerRadii::uniform(0.0)?,
        );
        let mut session = FrameSession::default();
        let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
            draft.draw(|leaf| {
                draw_inside_nested_clips(leaf, &clips, &|innermost| {
                    innermost.fill_rounded_rect(sharp, solid(200, 160, 60, 210));
                });
            });
        });
        parity_with_reference(scene)?.assert_within_bounds("sharp rect under nested clips");
    }
    Ok(())
}

fn starburst_contours(
    center: (f64, f64),
    radius: f64,
    spokes: u32,
) -> Result<Vec<PathContour>, DrawError> {
    let spread = std::f64::consts::TAU / (4.0 * f64::from(spokes));
    (0..spokes)
        .map(|step| {
            let base = std::f64::consts::TAU * f64::from(step) / f64::from(spokes);
            let point = |angle: f64| {
                (
                    center.0 + radius * angle.cos(),
                    center.1 + radius * angle.sin(),
                )
            };
            polyline(&[center, point(base - spread), point(base + spread)], true)
        })
        .collect()
}

fn dense_starburst_and_partial_row_wedge() -> Result<Arc<PathData>, DrawError> {
    let mut contours = starburst_contours((24.25, 24.5), 18.0, 36)?;
    contours.push(polyline(
        &[(50.25, 20.25), (50.25, 20.75), (60.0, 20.5)],
        true,
    )?);
    Ok(Arc::new(PathData::from_contours(contours)))
}

fn thirty_three_edge_tile_path() -> Result<Arc<PathData>, DrawError> {
    let center = (24.25, 24.25);
    let radius = 4.5;
    let corners = (0..33_u32)
        .map(|step| {
            let angle = std::f64::consts::TAU * f64::from(step) / 33.0;
            let reach = if step % 2 == 0 { radius } else { radius * 0.45 };
            (
                center.0 + reach * angle.cos(),
                center.1 + reach * angle.sin(),
            )
        })
        .collect::<Vec<_>>();
    Ok(Arc::new(PathData::from_contours(vec![
        polyline(&corners, true)?,
        polyline(&[(2.0, 2.0), (2.0, 62.0), (78.0, 62.0), (78.0, 2.0)], true)?,
    ])))
}

fn dense_two_pixel_tile_rosette() -> Result<Arc<PathData>, DrawError> {
    let contours = starburst_contours((12.25, 12.25), 11.25, 50)?;
    Ok(Arc::new(PathData::from_contours(contours)))
}

#[test]
fn vulkan_matches_reference_on_a_dense_tile_past_the_edge_mask_and_partial_row_edges()
-> Result<(), VulkanTestFailure> {
    let dense = dense_starburst_and_partial_row_wedge()?;
    let boundary = thirty_three_edge_tile_path()?;
    let rosette = dense_two_pixel_tile_rosette()?;
    let mut session = FrameSession::default();
    for rule in FillRule::ALL {
        let scene = record(&mut session, PixelExtent::new(80, 64)?, |draft| {
            draft.draw(|leaf| {
                leaf.fill_path(Arc::clone(&dense), rule, solid(230, 120, 60, 220));
                leaf.fill_path(Arc::clone(&boundary), rule, solid(80, 190, 230, 150));
                leaf.fill_path(Arc::clone(&rosette), rule, solid(190, 90, 210, 180));
            });
        });
        parity_with_reference(scene)?
            .assert_within_bounds(&format!("{rule:?} dense tile, 33-edge boundary, 2px tile"));
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_self_crossing_paths_outside_clips_and_tangent_arcs()
-> Result<(), VulkanTestFailure> {
    let bowtie = Arc::new(PathData::from_contours(vec![polyline(
        &[(6.25, 6.25), (14.75, 14.75), (14.75, 6.25), (6.25, 14.75)],
        true,
    )?]));
    let pentagram = Arc::new(PathData::from_contours(vec![polyline(
        &[
            (32.0, 4.5),
            (38.5, 22.5),
            (22.5, 11.5),
            (41.5, 11.5),
            (25.5, 22.5),
        ],
        true,
    )?]));
    let (center_x, center_y, radius) = (40.0, 40.0, 20.0);
    let diagonal = radius * std::f64::consts::FRAC_1_SQRT_2;
    let tangent_span = 10.0;
    let tangent_path = Arc::new(PathData::from_contours(vec![polyline(
        &[
            (center_x + radius, center_y - radius - 2.0),
            (center_x + radius, center_y + radius + 2.0),
            (
                center_x + diagonal + tangent_span,
                center_y + diagonal - tangent_span,
            ),
            (
                center_x + diagonal - tangent_span,
                center_y + diagonal + tangent_span,
            ),
            (center_x - 16.0, center_y + 16.0),
            (center_x + 14.0, center_y - 16.0),
        ],
        true,
    )?]));
    let disc = circle((center_x, center_y), radius)?;
    let outside_disc = Clip {
        shape: ClipShape::RoundedRect(disc),
        side: ClipSide::Outside,
    };
    let mut session = FrameSession::default();
    for rule in FillRule::ALL {
        let scene = record(&mut session, PixelExtent::new(80, 80)?, |draft| {
            draft.draw(|leaf| {
                leaf.fill_path(Arc::clone(&bowtie), rule, solid(90, 210, 140, 220));
                leaf.fill_path(Arc::clone(&pentagram), rule, solid(240, 180, 70, 210));
                leaf.clipped(disc, |inside| {
                    inside.fill_path(Arc::clone(&tangent_path), rule, solid(80, 150, 240, 200));
                });
                leaf.clipped(outside_disc.clone(), |outside| {
                    outside.fill_path(Arc::clone(&tangent_path), rule, solid(230, 80, 130, 190));
                });
            });
        });
        parity_with_reference(scene)?.assert_within_bounds(&format!(
            "{rule:?} self-crossing, outside clip, tangent arc"
        ));
    }
    Ok(())
}

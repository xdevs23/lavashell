// SPDX-License-Identifier: GPL-3.0-only
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, FillRule, FrameSession, Paint,
    PathCommand, PathContour, PathData, PixelExtent, PositiveScalar, RoundedRect, Stroke,
    StrokeCap, StrokeJoin, VectorPoint, WorkingColor,
};
use std::sync::Arc;

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    VectorPoint::new(x, y)
}

fn polyline(points: &[(f64, f64)], closed: bool) -> Result<PathContour, DrawError> {
    let mut commands = Vec::with_capacity(points.len() + 1);
    for (at, &(x, y)) in points.iter().enumerate() {
        let vertex = point(x, y)?;
        commands.push(if at == 0 {
            PathCommand::MoveTo(vertex)
        } else {
            PathCommand::LineTo(vertex)
        });
    }
    if closed {
        commands.push(PathCommand::Close);
    }
    Ok(PathContour::new(commands))
}

fn round_stroke(width: f64) -> Result<Stroke, DrawError> {
    Ok(Stroke {
        width: PositiveScalar::new(width)?,
        join: StrokeJoin::Round,
        cap: StrokeCap::Round,
    })
}

fn circle((x, y): (f64, f64), radius: f64) -> Result<RoundedRect, DrawError> {
    rounded([x - radius, y - radius, x + radius, y + radius], radius)
}

#[test]
fn vulkan_matches_reference_on_path_segments_that_turn_level_when_narrowed_to_f32()
-> Result<(), VulkanTestFailure> {
    let sliver = Arc::new(PathData::from_contours(vec![
        polyline(
            &[
                (2.0, 3000.0),
                (60.0, 3000.0 + 1e-9),
                (60.0, 3010.25),
                (31.3, 3004.0 - 1e-7),
                (2.0, 3010.25),
            ],
            true,
        )?,
        polyline(
            &(0..24_u8)
                .map(|step| {
                    let level = if step % 2 == 0 { 3020.5 } else { 3020.5 + 1e-8 };
                    (2.0 + f64::from(step) * 2.5, level)
                })
                .chain([(60.0, 3031.75), (2.0, 3031.75)])
                .collect::<Vec<_>>(),
            true,
        )?,
    ]));
    let stroke = round_stroke(2.5)?;
    let mut session = FrameSession::default();
    for rule in FillRule::ALL {
        let scene = record(&mut session, PixelExtent::new(64, 3040)?, |draft| {
            draft.draw(|leaf| {
                leaf.fill_path(Arc::clone(&sliver), rule, solid(240, 90, 70, 230));
                leaf.stroke_path(Arc::clone(&sliver), stroke, solid(60, 200, 230, 160));
            });
        });
        parity_with_reference(scene)?.assert_within_bounds(&format!("{rule:?} level slivers"));
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_rounded_rects_and_bands_with_tiny_radii()
-> Result<(), VulkanTestFailure> {
    let corner = |x: f64, y: f64| CornerRadius::elliptical(x, y);
    let tiny = [
        CornerRadii::uniform(1e-3)?,
        CornerRadii::uniform(1e-20)?,
        CornerRadii::all(corner(1e-4, 30.0)?),
        CornerRadii::new(
            corner(30.0, 1e-4)?,
            corner(1e-20, 30.0)?,
            corner(0.0, 0.0)?,
            corner(12.0, 12.0)?,
        ),
    ];
    let bands = ([0.0, 44.0, 88.0, 132.0].into_iter().zip(tiny))
        .map(|(offset, radii)| {
            let shape = |inset: f64| {
                let edges = [4.3 + offset, 6.1, 44.7 + offset, 90.2].map(|edge| edge + inset);
                let [min_x, min_y, max_x, max_y] = edges;
                Ok::<_, DrawError>(RoundedRect::new(
                    rect(min_x, min_y, max_x - 2.0 * inset, max_y - 2.0 * inset)?,
                    radii,
                ))
            };
            Ok((shape(0.0)?, shape(1.5)?))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let turned =
        AffineTransform::translation(96.0, 20.0)?.concat(AffineTransform::rotation(0.3)?)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(192, 192)?, |draft| {
        draft.draw(|leaf| {
            for &(outer, inner) in &bands {
                leaf.fill_rounded_rect(outer, solid(90, 180, 140, 160));
                leaf.fill_band(outer, inner, solid(240, 240, 255, 220));
                leaf.transformed(turned, |turned| {
                    turned.fill_band(outer, inner, solid(240, 120, 60, 200));
                });
            }
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("tiny radii");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_the_edge_of_a_ring_whose_radius_spans_hundreds_of_pixels()
-> Result<(), VulkanTestFailure> {
    let center = (427.3, 506.6);
    let (outer, inner) = (circle(center, 520.0)?, circle(center, 511.25)?);
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(256, 256)?, |draft| {
        draft.draw(|leaf| leaf.fill_band(outer, inner, solid(200, 70, 60, 255)));
    });
    parity_with_reference(scene)?.assert_within_bounds("ring of radius 520");
    Ok(())
}

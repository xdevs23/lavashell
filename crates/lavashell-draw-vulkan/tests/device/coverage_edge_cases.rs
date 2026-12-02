// SPDX-License-Identifier: GPL-3.0-only
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    AffineTransform, Clip, ClipShape, ClipSide, CornerRadii, CornerRadius, DrawError, FillRule,
    FrameSession, LeafDraft, Paint, PathCommand, PathContour, PathData, PixelExtent,
    PositiveScalar, RoundedRect, Stroke, StrokeCap, StrokeJoin, VectorPoint, WorkingColor,
};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

mod winding_regions;

const TALL_SCREEN: [u32; 2] = [1440, 3120];
const DASHES: u32 = 60;
const ICONS: u32 = 5;
const ICON_PIXELS: f64 = 84.0;
const CUBIC_HANDLE_OF_A_QUARTER_CIRCLE: f64 = 0.552_284_749_830_793_4;

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    Ok(VectorPoint::new(x, y)?)
}

fn circle_contour((x, y): (f64, f64), radius: f64) -> Result<PathContour, DrawError> {
    let handle = radius * CUBIC_HANDLE_OF_A_QUARTER_CIRCLE;
    let mut commands = vec![PathCommand::MoveTo(point(x + radius, y)?)];
    for quarter in 0..4_u8 {
        let (start_sin, start_cos) = (FRAC_PI_2 * f64::from(quarter)).sin_cos();
        let (end_sin, end_cos) = (FRAC_PI_2 * f64::from(quarter + 1)).sin_cos();
        commands.push(PathCommand::CubicTo(
            point(
                x + radius * start_cos - handle * start_sin,
                y + radius * start_sin + handle * start_cos,
            )?,
            point(
                x + radius * end_cos + handle * end_sin,
                y + radius * end_sin - handle * end_cos,
            )?,
            point(x + radius * end_cos, y + radius * end_sin)?,
        ));
    }
    commands.push(PathCommand::Close);
    Ok(PathContour::new(commands))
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

fn car_icon((x, y): (f64, f64), size: f64) -> Result<Arc<PathData>, DrawError> {
    let at = |u: f64, v: f64| point(x + u * size, y + v * size);
    let body = PathContour::new(vec![
        PathCommand::MoveTo(at(0.08, 0.68)?),
        PathCommand::LineTo(at(0.08, 0.5)?),
        PathCommand::CubicTo(at(0.1, 0.42)?, at(0.16, 0.4)?, at(0.22, 0.38)?),
        PathCommand::LineTo(at(0.32, 0.2)?),
        PathCommand::QuadTo(at(0.36, 0.16)?, at(0.44, 0.16)?),
        PathCommand::LineTo(at(0.62, 0.16)?),
        PathCommand::QuadTo(at(0.68, 0.16)?, at(0.72, 0.22)?),
        PathCommand::LineTo(at(0.82, 0.38)?),
        PathCommand::CubicTo(at(0.88, 0.4)?, at(0.92, 0.44)?, at(0.92, 0.5)?),
        PathCommand::LineTo(at(0.92, 0.68)?),
        PathCommand::Close,
    ]);
    Ok(Arc::new(PathData::from_contours(vec![
        body,
        circle_contour((x + 0.27 * size, y + 0.7 * size), 0.1 * size)?,
        circle_contour((x + 0.73 * size, y + 0.7 * size), 0.1 * size)?,
        polyline(
            &[
                (x + 0.1 * size, y + 0.1 * size),
                (x + 0.9 * size, y + 0.9 * size),
            ],
            false,
        )?,
    ])))
}

fn signal_icon((x, y): (f64, f64), size: f64) -> Result<Arc<PathData>, DrawError> {
    let at = |u: f64, v: f64| point(x + u * size, y + v * size);
    let arc = |reach: f64| -> Result<PathContour, DrawError> {
        Ok(PathContour::new(vec![
            PathCommand::MoveTo(at(0.5 - reach, 0.8 - reach * 0.6)?),
            PathCommand::QuadTo(
                at(0.5, 0.8 - reach * 1.4)?,
                at(0.5 + reach, 0.8 - reach * 0.6)?,
            ),
        ]))
    };
    Ok(Arc::new(PathData::from_contours(vec![
        arc(0.42)?,
        arc(0.28)?,
        arc(0.14)?,
        circle_contour((x + 0.5 * size, y + 0.84 * size), 0.04 * size)?,
        polyline(
            &[
                (x + 0.12 * size, y + 0.08 * size),
                (x + 0.88 * size, y + 0.92 * size),
            ],
            false,
        )?,
    ])))
}

fn round_stroke(width: f64) -> Result<Stroke, DrawError> {
    Ok(Stroke {
        width: PositiveScalar::new(width)?,
        join: StrokeJoin::Round,
        cap: StrokeCap::Round,
    })
}

fn pill([min_x, min_y, max_x, max_y]: [f64; 4]) -> Result<RoundedRect, DrawError> {
    rounded([min_x, min_y, max_x, max_y], (max_y - min_y) / 2.0)
}

fn circle((x, y): (f64, f64), radius: f64) -> Result<RoundedRect, DrawError> {
    rounded([x - radius, y - radius, x + radius, y + radius], radius)
}

struct ActionButton {
    face: RoundedRect,
    hole: RoundedRect,
    icon: Arc<PathData>,
}

struct TallScreen {
    screen: RoundedRect,
    canvas: RoundedRect,
    dashes: Vec<RoundedRect>,
    ring: (RoundedRect, RoundedRect),
    car: Arc<PathData>,
    bar: (RoundedRect, RoundedRect),
    buttons: Vec<ActionButton>,
    stroke: Stroke,
}

impl TallScreen {
    fn new() -> Result<Self, DrawError> {
        let [width, height] = TALL_SCREEN.map(f64::from);
        let dashes = (0..DASHES)
            .map(|dash| {
                let top = 420.3 + f64::from(dash) * 40.0;
                Ok(RoundedRect::sharp(rect(716.6, top, 723.6, top + 24.5)?))
            })
            .collect::<Result<_, DrawError>>()?;
        let buttons = (0..ICONS)
            .map(|icon| {
                let left = 210.0 + f64::from(icon) * 220.0;
                let center = (left + ICON_PIXELS / 2.0, 2960.0);
                let corner = (left, 2918.0);
                Ok(ActionButton {
                    face: circle(center, 70.0)?,
                    hole: circle(center, 63.0)?,
                    icon: if icon % 2 == 0 {
                        car_icon(corner, ICON_PIXELS)?
                    } else {
                        signal_icon(corner, ICON_PIXELS)?
                    },
                })
            })
            .collect::<Result<_, DrawError>>()?;
        Ok(Self {
            screen: rounded([0.0, 0.0, width, height], 48.0)?,
            canvas: RoundedRect::sharp(rect(80.0, 180.0, 1360.0, 2840.0)?),
            dashes,
            ring: (
                circle((720.0, 1460.0), 520.0)?,
                circle((720.0, 1460.0), 511.25)?,
            ),
            car: car_icon((560.0, 1300.0), 320.0)?,
            bar: (
                pill([120.0, 2860.0, 1320.0, 3060.0])?,
                pill([127.0, 2867.0, 1313.0, 3053.0])?,
            ),
            buttons,
            stroke: round_stroke(7.0)?,
        })
    }

    fn draw(&self, leaf: &mut LeafDraft) {
        leaf.clipped(self.screen, |screen| {
            screen.clipped(self.canvas, |canvas| {
                for dash in &self.dashes {
                    canvas.fill_rounded_rect(*dash, solid(150, 160, 180, 255));
                }
            });
            screen.fill_band(self.ring.0, self.ring.1, solid(200, 70, 60, 255));
            screen.stroke_path(Arc::clone(&self.car), self.stroke, solid(200, 70, 60, 255));
            screen.fill_band(self.bar.0, self.bar.1, solid(90, 110, 140, 255));
            for button in &self.buttons {
                screen.fill_rounded_rect(button.face, solid(36, 40, 52, 255));
                screen.fill_band(button.face, button.hole, solid(120, 130, 160, 255));
                screen.stroke_path(
                    Arc::clone(&button.icon),
                    self.stroke,
                    solid(220, 225, 235, 255),
                );
            }
        });
    }
}

#[test]
fn vulkan_matches_reference_on_a_tall_screen_of_dashes_ring_borders_and_path_icons()
-> Result<(), VulkanTestFailure> {
    let [width, height] = TALL_SCREEN;
    let screen = TallScreen::new()?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(width, height)?, |draft| {
        draft.draw(|leaf| screen.draw(leaf));
    });
    parity_with_reference(scene)?.assert_within_bounds("tall screen");
    Ok(())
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
fn vulkan_matches_reference_on_concentric_ring_borders_of_circles_pills_and_ellipses()
-> Result<(), VulkanTestFailure> {
    let center = (128.3, 127.6);
    let rings = [(120.0, 1.0), (110.5, 0.5), (96.25, 2.25), (64.0, 63.5)]
        .into_iter()
        .map(|(outer, width)| Ok((circle(center, outer)?, circle(center, outer - width)?)))
        .collect::<Result<Vec<_>, DrawError>>()?;
    let pills = [
        (
            pill([20.4, 200.2, 236.6, 248.8])?,
            pill([20.9, 200.7, 236.1, 248.3])?,
        ),
        (
            pill([60.0, 16.0, 68.0, 112.0])?,
            pill([61.5, 17.5, 66.5, 110.5])?,
        ),
    ];
    let elliptical = CornerRadii::all(CornerRadius::elliptical(40.0, 12.0)?);
    let ellipse = (
        RoundedRect::new(rect(150.0, 20.0, 250.0, 60.0)?, elliptical),
        RoundedRect::new(
            rect(152.0, 22.0, 248.0, 58.0)?,
            CornerRadii::all(CornerRadius::elliptical(38.0, 10.0)?),
        ),
    );
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(256, 256)?, |draft| {
        draft.draw(|leaf| {
            for &(outer, inner) in &rings {
                leaf.fill_band(outer, inner, solid(240, 190, 90, 230));
            }
            for (outer, inner) in pills.into_iter().chain([ellipse]) {
                leaf.fill_band(outer, inner, solid(90, 180, 240, 220));
            }
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("concentric rings");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_bands_and_paths_under_overlapping_curved_clips()
-> Result<(), VulkanTestFailure> {
    let outer_clip = rounded([4.2, 6.7, 120.4, 118.9], 48.0)?;
    let inner_clip = circle((70.3, 60.1), 52.6)?;
    let lens = Arc::new(PathData::from_contours(vec![circle_contour(
        (40.2, 70.4),
        38.7,
    )?]));
    let punched = Arc::new(PathData::from_contours(vec![circle_contour(
        (88.1, 88.6),
        14.3,
    )?]));
    let (outer, inner) = (circle((64.0, 64.0), 46.0)?, circle((71.5, 58.25), 40.0)?);
    let icon = signal_icon((24.0, 24.0), 80.0)?;
    let stroke = round_stroke(5.0)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(outer_clip, |first| {
                first.clipped(inner_clip, |second| {
                    let lens_clip = Clip {
                        shape: ClipShape::Path {
                            path: Arc::clone(&lens),
                            rule: FillRule::NonZero,
                        },
                        side: ClipSide::Inside,
                    };
                    second.clipped(lens_clip, |third| {
                        third.fill_band(outer, inner, solid(240, 90, 70, 230));
                    });
                    let punch = Clip {
                        shape: ClipShape::Path {
                            path: Arc::clone(&punched),
                            rule: FillRule::EvenOdd,
                        },
                        side: ClipSide::Outside,
                    };
                    second.clipped(punch, |third| {
                        third.stroke_path(Arc::clone(&icon), stroke, solid(60, 200, 230, 200));
                    });
                });
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("overlapping curved clips");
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

// SPDX-License-Identifier: GPL-3.0-only
use super::{
    DualSourceBlending, Parity, TestDevice, VulkanTestFailure, max_code_steps, on_test_device,
    output_of, parity_on, parity_with_reference, record, reference_frame, with_test_device,
    working_excess, working_of,
};
use lavashell_draw::{
    AffineTransform, BlendMode, CanvasBackend, DrawError, FrameDraft, FramePlanner, FrameSession,
    GlyphFaceId, GlyphMask, GlyphMaskKey, GlyphMaskKind, GlyphMaskPixels, GlyphMasks,
    GlyphPositioning, GlyphRun, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, HostTarget, InterpolationSpace, OutputColorSpace, Paint, PathCommand,
    PathContour, PathData, PixelExtent, PixelRect, PositionedGlyph, PositiveScalar,
    ReadbackRequest, RunGlyph, UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_reference::{ReferencePrecision, WriteCounts};
use lavashell_error_chain::erased_failure::ErasedFailure;
use std::ops::Range;
use std::sync::Arc;

const GLYPH_SIZE: f64 = 14.0;
const ADVANCE: f64 = 9.37;

struct SlantedLetter;

fn letter_outline(size: f64, pen: f64) -> Result<PathData, DrawError> {
    let corner = |right: f64, down: f64| VectorPoint::new(pen + right * size, down * size);
    let contour = |[first, rest @ ..]: [(f64, f64); 4]| {
        let mut commands = vec![PathCommand::MoveTo(corner(first.0, first.1)?)];
        for (right, down) in rest {
            commands.push(PathCommand::LineTo(corner(right, down)?));
        }
        commands.push(PathCommand::Close);
        Ok::<_, DrawError>(PathContour::new(commands))
    };
    Ok(PathData::from_contours(vec![
        contour([(0.07, -0.71), (0.29, -0.71), (0.56, 0.0), (0.33, 0.0)])?,
        contour([(0.02, -0.36), (0.61, -0.36), (0.61, -0.27), (0.02, -0.27)])?,
    ]))
}

impl GlyphMasks for SlantedLetter {
    fn outline(&self, key: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        (letter_outline(key.size.get(), key.subpixel.offset()))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

pub(super) struct Line {
    kind: GlyphMaskKind,
    positioning: GlyphPositioning,
    glyphs: Range<u32>,
    pen: [f64; 2],
}

impl Line {
    pub(super) const fn quarter_pixel(
        kind: GlyphMaskKind,
        glyphs: Range<u32>,
        pen: [f64; 2],
    ) -> Self {
        Self {
            kind,
            positioning: GlyphPositioning::QuarterPixel,
            glyphs,
            pen,
        }
    }

    pub(super) fn run(&self) -> Result<Arc<GlyphRun>, VulkanTestFailure> {
        let face = GlyphFaceId::next().ok_or(VulkanTestFailure::FaceIdsUsedUp)?;
        let [x, y] = self.pen;
        let positioned = (self.glyphs.clone().zip(0_u32..))
            .map(|(glyph, column)| {
                let pen = x + f64::from(column) * ADVANCE;
                Ok(PositionedGlyph {
                    glyph: RunGlyph {
                        face,
                        glyph,
                        size: PositiveScalar::new(GLYPH_SIZE)?,
                    },
                    origin: VectorPoint::new(pen, y)?,
                    ink: PixelRect::from_edges(
                        pen - 2.0,
                        y - GLYPH_SIZE,
                        pen + GLYPH_SIZE,
                        y + 4.0,
                    )?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let run = GlyphRun::new(
            positioned,
            self.positioning,
            self.kind,
            Arc::new(SlantedLetter),
        )?;
        Ok(Arc::new(run.ok_or(VulkanTestFailure::NoGlyphs)?))
    }
}

pub(super) fn ink() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(236, 238, 244, 255))
}

fn gradient_ink() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::new(0.0)?,
            WorkingColor::from_srgb_u8(250, 120, 60, 220),
        ),
        vec![GradientStop::new(
            UnitInterval::new(1.0)?,
            WorkingColor::from_srgb_u8(60, 170, 250, 160),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(64.0, 0.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::LinearRec2020,
    )?)))
}

fn draw_lines(
    draft: &mut FrameDraft<'_>,
    lines: Vec<(Arc<GlyphRun>, Paint)>,
    skewed: Option<(Arc<GlyphRun>, AffineTransform)>,
) {
    draft.draw(|leaf| {
        for (run, paint) in lines {
            leaf.draw_glyphs(run, paint);
        }
        if let Some((run, skew)) = skewed {
            leaf.transformed(skew, |transformed| transformed.draw_glyphs(run, ink()));
        }
    });
}

#[test]
fn vulkan_matches_reference_on_grayscale_and_aliased_runs_at_quarter_and_whole_pixels()
-> Result<(), VulkanTestFailure> {
    let whole_pixel = Line {
        positioning: GlyphPositioning::WholePixel,
        ..Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [3.6, 46.4])
    };
    let lines = vec![
        (
            Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [2.3, 14.6]).run()?,
            ink(),
        ),
        (
            Line::quarter_pixel(GlyphMaskKind::Aliased, 0..6, [2.8, 30.2]).run()?,
            ink(),
        ),
        (whole_pixel.run()?, gradient_ink()?),
    ];
    let skewed = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..4, [4.0, 60.0]).run()?;
    let skew = AffineTransform::new([1.0, 0.0, -0.3, 1.0, 14.0, 0.0])?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(64, 64)?, |draft| {
        draw_lines(draft, lines, Some((skewed, skew)));
    });
    parity_with_reference(scene)?.assert_within_bounds("grayscale and aliased glyphs");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_subpixel_runs_with_and_without_dual_source_blending()
-> Result<(), VulkanTestFailure> {
    for dual_source in DualSourceBlending::ALL {
        on_test_device(dual_source, |test_device| {
            let lines = vec![
                (
                    Line::quarter_pixel(GlyphMaskKind::SubpixelRgb, 0..6, [2.3, 14.6]).run()?,
                    ink(),
                ),
                (
                    Line::quarter_pixel(GlyphMaskKind::SubpixelBgr, 0..6, [2.55, 30.2]).run()?,
                    gradient_ink()?,
                ),
                (
                    Line::quarter_pixel(GlyphMaskKind::SubpixelRgb, 0..6, [3.1, 46.9]).run()?,
                    ink().with_blend(BlendMode::Plus),
                ),
            ];
            let mut session = FrameSession::default();
            let scene = record(&mut session, PixelExtent::new(64, 52)?, |draft| {
                draw_lines(draft, lines, None);
            });
            parity_on(test_device, scene)?
                .assert_within_bounds(&format!("subpixel glyphs with {dual_source:?} dual source"));
            Ok(())
        })?;
    }
    Ok(())
}

fn parity_on_surface(
    test_device: &mut TestDevice,
    target: &mut HostTarget,
    lines: &[Line],
) -> Result<Parity, VulkanTestFailure> {
    let runs = (lines.iter())
        .map(|line| Ok((line.run()?, ink())))
        .collect::<Result<Vec<_>, VulkanTestFailure>>()?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, target.extent(), |draft| {
        draw_lines(draft, runs, None);
    });
    let plan = FramePlanner::default().plan(scene)?;
    let drawn =
        test_device
            .backend
            .execute_plan(target, &plan, ReadbackRequest::WorkingAndOutputPixels)?;
    let space = OutputColorSpace::SrgbRgba8;
    let exact = reference_frame(ReferencePrecision::ExactF64, scene, space)?;
    let stored = reference_frame(ReferencePrecision::WorkingRgba16F, scene, space)?;
    Ok(Parity {
        output_code_steps: max_code_steps(output_of(&drawn)?, output_of(&exact)?)?,
        working: working_excess(
            working_of(&drawn)?,
            working_of(&stored)?,
            &WriteCounts::of(&plan)?,
        ),
    })
}

#[test]
fn vulkan_matches_reference_on_one_surface_while_its_atlas_grows_and_releases_pages()
-> Result<(), VulkanTestFailure> {
    let few = || {
        vec![Line::quarter_pixel(
            GlyphMaskKind::Grayscale,
            0..3,
            [2.3, 14.6],
        )]
    };
    let rows = (0..10_u32).map(|row| {
        let glyphs = row * 13..(row + 1) * 13;
        Line::quarter_pixel(
            GlyphMaskKind::Grayscale,
            glyphs,
            [1.4, 14.6 + f64::from(row) * 12.0],
        )
    });
    let many: Vec<Line> = rows
        .chain([Line::quarter_pixel(
            GlyphMaskKind::SubpixelRgb,
            0..13,
            [1.9, 134.0],
        )])
        .collect();
    with_test_device(|test_device| {
        let mut target = HostTarget::new(PixelExtent::new(128, 140)?, OutputColorSpace::SrgbRgba8);
        let frames = [
            few(),
            many,
            few(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            few(),
        ];
        for (frame, lines) in frames.iter().enumerate() {
            parity_on_surface(test_device, &mut target, lines)?
                .assert_within_bounds(&format!("glyph frame {frame}"));
        }
        Ok(())
    })
}

const ODD_MASK_SIDES: [(u16, u16); 6] = [(1, 1), (3, 5), (7, 11), (5, 3), (2, 7), (9, 1)];

struct OddSizedMasks;

impl GlyphMasks for OddSizedMasks {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }

    fn rasterize(&self, key: &GlyphMaskKey) -> Result<Option<GlyphMask>, ErasedFailure> {
        let Some(&(width, height)) = usize::try_from(key.glyph)
            .ok()
            .and_then(|glyph| ODD_MASK_SIDES.get(glyph))
        else {
            return Ok(None);
        };
        let extent =
            PixelExtent::new(u32::from(width), u32::from(height)).map_err(ErasedFailure::of)?;
        let levels = (64_u8..=255).cycle().take(extent.pixel_count()).collect();
        GlyphMask::new(0, -i32::from(height), extent, GlyphMaskPixels::R8(levels))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn odd_sized_mask_run(pen: [f64; 2]) -> Result<Arc<GlyphRun>, VulkanTestFailure> {
    let face = GlyphFaceId::next().ok_or(VulkanTestFailure::FaceIdsUsedUp)?;
    let [x, y] = pen;
    let positioned = (0_u32..)
        .zip(ODD_MASK_SIDES)
        .map(|(glyph, (width, height))| {
            let left = x + f64::from(glyph) * 11.0;
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph,
                    size: PositiveScalar::new(GLYPH_SIZE)?,
                },
                origin: VectorPoint::new(left, y)?,
                ink: PixelRect::from_edges(
                    left,
                    y - f64::from(height),
                    left + f64::from(width),
                    y,
                )?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let run = GlyphRun::new(
        positioned,
        GlyphPositioning::WholePixel,
        GlyphMaskKind::Grayscale,
        Arc::new(OddSizedMasks),
    )?;
    Ok(Arc::new(run.ok_or(VulkanTestFailure::NoGlyphs)?))
}

#[test]
fn vulkan_matches_reference_on_odd_sized_grayscale_masks_uploaded_back_to_back()
-> Result<(), VulkanTestFailure> {
    let run = odd_sized_mask_run([2.0, 16.0])?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(72, 20)?, |draft| {
        draw_lines(draft, vec![(run, ink())], None);
    });
    parity_with_reference(scene)?.assert_within_bounds("odd-sized grayscale masks");
    Ok(())
}

const LARGE_MASK_SIDE: u8 = 180;
const LARGE_GLYPHS: u32 = 12;
const LARGE_GLYPH_COLUMNS: u32 = 4;
const OVERLAPPING_GLYPH_STEP: u32 = 120;

struct StripedMasks;

impl GlyphMasks for StripedMasks {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }

    fn rasterize(&self, key: &GlyphMaskKey) -> Result<Option<GlyphMask>, ErasedFailure> {
        let side = u32::from(LARGE_MASK_SIDE);
        let extent = PixelExtent::new(side, side).map_err(ErasedFailure::of)?;
        let shift = key.glyph.to_le_bytes()[0].wrapping_mul(17);
        let levels = (0..LARGE_MASK_SIDE)
            .flat_map(|y| {
                (0..LARGE_MASK_SIDE).map(move |x| x.wrapping_add(y).wrapping_add(shift) % 64 * 4)
            })
            .collect();
        GlyphMask::new(0, 0, extent, GlyphMaskPixels::R8(levels))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn overlapping_striped_run(
    face: GlyphFaceId,
    glyphs: impl IntoIterator<Item = u32>,
    [left, top]: [u32; 2],
) -> Result<Arc<GlyphRun>, VulkanTestFailure> {
    let (side, step) = (
        f64::from(LARGE_MASK_SIDE),
        f64::from(OVERLAPPING_GLYPH_STEP),
    );
    let positioned = (glyphs.into_iter())
        .map(|glyph| {
            let (column, row) = (glyph % LARGE_GLYPH_COLUMNS, glyph / LARGE_GLYPH_COLUMNS);
            let x = f64::from(left) + f64::from(column) * step;
            let y = f64::from(top) + f64::from(row) * step;
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph,
                    size: PositiveScalar::new(side)?,
                },
                origin: VectorPoint::new(x, y)?,
                ink: PixelRect::from_edges(x, y, x + side, y + side)?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let run = GlyphRun::new(
        positioned,
        GlyphPositioning::WholePixel,
        GlyphMaskKind::Grayscale,
        Arc::new(StripedMasks),
    )?;
    Ok(Arc::new(run.ok_or(VulkanTestFailure::NoGlyphs)?))
}

fn overlapping_glyphs_extent() -> Result<PixelExtent, DrawError> {
    let rows = LARGE_GLYPHS / LARGE_GLYPH_COLUMNS;
    let reach = |cells: u32| (cells - 1) * OVERLAPPING_GLYPH_STEP + u32::from(LARGE_MASK_SIDE);
    PixelExtent::new(reach(LARGE_GLYPH_COLUMNS) + 32, reach(rows) + 32)
}

#[test]
fn vulkan_matches_reference_on_translucent_glyphs_of_one_run_drawn_over_each_other_under_source_over_and_plus()
-> Result<(), VulkanTestFailure> {
    let face = GlyphFaceId::next().ok_or(VulkanTestFailure::FaceIdsUsedUp)?;
    let lines = vec![
        (
            overlapping_striped_run(face, 0..LARGE_GLYPHS, [4, 4])?,
            Paint::solid(WorkingColor::from_srgb_u8(230, 40, 50, 180)),
        ),
        (
            overlapping_striped_run(face, 0..LARGE_GLYPHS, [20, 14])?,
            Paint::solid(WorkingColor::from_srgb_u8(60, 220, 90, 130)).with_blend(BlendMode::Plus),
        ),
    ];
    let mut session = FrameSession::default();
    let scene = record(&mut session, overlapping_glyphs_extent()?, |draft| {
        draw_lines(draft, lines, None);
    });
    parity_with_reference(scene)?
        .assert_within_bounds("translucent glyphs of one run over each other");
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_translucent_glyphs_of_several_atlas_pages_drawn_over_each_other_out_of_page_order()
-> Result<(), VulkanTestFailure> {
    let face = GlyphFaceId::next().ok_or(VulkanTestFailure::FaceIdsUsedUp)?;
    let rows = LARGE_GLYPHS / LARGE_GLYPH_COLUMNS;
    let pages_in_turn = || {
        (0..LARGE_GLYPH_COLUMNS)
            .flat_map(move |column| (0..rows).map(move |row| row * LARGE_GLYPH_COLUMNS + column))
    };
    let lines = vec![
        (
            overlapping_striped_run(face, 0..LARGE_GLYPHS, [4, 4])?,
            Paint::solid(WorkingColor::from_srgb_u8(230, 40, 50, 180)),
        ),
        (
            overlapping_striped_run(face, pages_in_turn(), [16, 12])?,
            Paint::solid(WorkingColor::from_srgb_u8(40, 90, 240, 150)),
        ),
        (
            overlapping_striped_run(face, pages_in_turn(), [10, 20])?,
            Paint::solid(WorkingColor::from_srgb_u8(60, 220, 90, 130)).with_blend(BlendMode::Plus),
        ),
        (
            overlapping_striped_run(face, pages_in_turn().rev(), [22, 6])?,
            Paint::solid(WorkingColor::from_srgb_u8(250, 200, 40, 170)),
        ),
    ];
    let mut session = FrameSession::default();
    let scene = record(&mut session, overlapping_glyphs_extent()?, |draft| {
        draw_lines(draft, lines, None);
    });
    parity_with_reference(scene)?
        .assert_within_bounds("translucent glyphs of several atlas pages over each other");
    Ok(())
}

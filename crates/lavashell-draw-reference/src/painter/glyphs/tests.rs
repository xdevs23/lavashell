// SPDX-License-Identifier: GPL-3.0-only
use crate::{ReferenceBackend, ReferencePrecision};
use lavashell_draw::{
    AffineTransform, CanvasBackend, DrawError, FillRule, FramePlanner, FrameSession, GlyphFaceId,
    GlyphMaskKey, GlyphMaskKind, GlyphMasks, GlyphPositioning, GlyphRun, HostTarget, LeafDraft,
    OutputColorSpace, Paint, PathCommand, PathContour, PathData, PixelExtent, PixelRect,
    PositionedGlyph, PositiveScalar, ReadbackRequest, RunGlyph, VectorPoint, WorkingColor,
    WorkingImage, WorkingPixel,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum GlyphTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the test has no {0}")]
    Missing(&'static str),
}

const GLYPH_SIZE: f64 = 10.0;
const HALF_A_LEVEL_OF_AN_EIGHT_BIT_MASK: f64 = 0.5 / 255.0;

struct Bar {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Bar {
    const WIDE: Self = Self {
        left: 0.115,
        top: -0.5,
        right: 0.355,
        bottom: 0.0,
    };

    fn outline_at(&self, size: f64, pen: [f64; 2]) -> Result<PathData, DrawError> {
        let [x, y] = pen;
        let corner = |right: f64, down: f64| VectorPoint::new(x + right * size, y + down * size);
        Ok(PathData::from_contours(vec![PathContour::new(vec![
            PathCommand::MoveTo(corner(self.left, self.top)?),
            PathCommand::LineTo(corner(self.right, self.top)?),
            PathCommand::LineTo(corner(self.right, self.bottom)?),
            PathCommand::LineTo(corner(self.left, self.bottom)?),
            PathCommand::Close,
        ])]))
    }
}

impl GlyphMasks for Bar {
    fn outline(&self, key: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        (self.outline_at(key.size.get(), [key.subpixel.offset(), 0.0]))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn paint_color() -> WorkingColor {
    WorkingColor::from_srgb_u8(30, 90, 200, 255)
}

fn paint() -> Paint {
    Paint::solid(paint_color())
}

fn run_of(
    bar: Bar,
    kind: GlyphMaskKind,
    origin: [f64; 2],
) -> Result<Arc<GlyphRun>, GlyphTestFailure> {
    run_positioned(GlyphPositioning::QuarterPixel, bar, kind, &[origin])
}

fn run_positioned(
    positioning: GlyphPositioning,
    bar: Bar,
    kind: GlyphMaskKind,
    origins: &[[f64; 2]],
) -> Result<Arc<GlyphRun>, GlyphTestFailure> {
    let face = GlyphFaceId::next().ok_or(GlyphTestFailure::Missing("face id"))?;
    let glyphs = (origins.iter())
        .map(|&[x, y]| {
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph: 1,
                    size: PositiveScalar::new(GLYPH_SIZE)?,
                },
                origin: VectorPoint::new(x, y)?,
                ink: PixelRect::from_edges(
                    x + bar.left * GLYPH_SIZE,
                    y + bar.top * GLYPH_SIZE,
                    x + bar.right * GLYPH_SIZE,
                    y + bar.bottom * GLYPH_SIZE,
                )?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let run = GlyphRun::new(glyphs, positioning, kind, Arc::new(bar))?;
    Ok(Arc::new(run.ok_or(GlyphTestFailure::Missing("glyph"))?))
}

fn render(
    transform: AffineTransform,
    draw: impl FnOnce(&mut LeafDraft),
) -> Result<WorkingImage, GlyphTestFailure> {
    let extent = PixelExtent::new(24, 24)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(|leaf| leaf.transformed(transform, draw));
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
    let mut backend = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let _frame =
        backend.execute_plan(&mut target, &plan, ReadbackRequest::WorkingAndOutputPixels)?;
    let root = (backend.root_image()).ok_or(GlyphTestFailure::Missing("root image"))?;
    Ok(root.clone())
}

fn glyphs_drawn(
    transform: AffineTransform,
    run: Arc<GlyphRun>,
) -> Result<WorkingImage, GlyphTestFailure> {
    render(transform, |leaf| leaf.draw_glyphs(run, paint()))
}

fn outline_filled(
    transform: AffineTransform,
    outline: PathData,
) -> Result<WorkingImage, GlyphTestFailure> {
    render(transform, |leaf| {
        leaf.fill_path(Arc::new(outline), FillRule::NonZero, paint());
    })
}

fn largest_channel_difference(drawn: &WorkingImage, expected: &WorkingImage) -> f64 {
    (drawn.pixels().iter().zip(expected.pixels()))
        .flat_map(|(drawn, expected)| {
            (drawn.channels().into_iter())
                .zip(expected.channels())
                .map(|(drawn, expected)| (drawn - expected).abs())
        })
        .fold(0.0, f64::max)
}

fn covered(coverage: [f64; 4]) -> Result<WorkingPixel, DrawError> {
    let source = paint_color().to_premultiplied().channels();
    Ok(WorkingPixel::new(
        [0, 1, 2, 3].map(|channel| source[channel] * coverage[channel]),
    )?)
}

fn row_under_glyph(image: &WorkingImage) -> Vec<WorkingPixel> {
    (0..6).map(|x| image.pixel(x, 4)).collect()
}

#[test]
fn a_grayscale_mask_covers_each_pixel_under_it_by_its_level() -> Result<(), GlyphTestFailure> {
    let bar = Bar {
        left: 0.0,
        top: -0.1,
        right: 0.12,
        bottom: 0.0,
    };
    let run = run_of(bar, GlyphMaskKind::Grayscale, [3.0, 5.0])?;
    let image = glyphs_drawn(AffineTransform::IDENTITY, run)?;
    let none = WorkingPixel::TRANSPARENT;
    assert_eq!(
        row_under_glyph(&image),
        [
            none,
            none,
            none,
            covered([1.0; 4])?,
            covered([0.2; 4])?,
            none
        ]
    );
    Ok(())
}

#[test]
fn an_aliased_mask_covers_each_pixel_whose_centre_its_outline_holds_fully_and_no_other()
-> Result<(), GlyphTestFailure> {
    let bar = Bar {
        left: 0.0,
        top: -0.1,
        right: 0.16,
        bottom: 0.0,
    };
    let run = run_of(bar, GlyphMaskKind::Aliased, [3.0, 5.0])?;
    let image = glyphs_drawn(AffineTransform::IDENTITY, run)?;
    let none = WorkingPixel::TRANSPARENT;
    let full = covered([1.0; 4])?;
    assert_eq!(
        row_under_glyph(&image),
        [none, none, none, full, full, none]
    );
    Ok(())
}

#[test]
fn a_subpixel_mask_covers_each_colour_channel_by_its_own_level() -> Result<(), GlyphTestFailure> {
    let bar = Bar {
        left: 0.0,
        top: -0.1,
        right: 0.04,
        bottom: 0.0,
    };
    let run = run_of(bar, GlyphMaskKind::SubpixelRgb, [2.0, 5.0])?;
    let image = glyphs_drawn(AffineTransform::IDENTITY, run)?;
    assert_eq!(row_under_glyph(&image)[2], covered([1.0, 0.2, 0.0, 0.4])?);
    Ok(())
}

#[test]
fn a_glyph_between_pixels_draws_its_outline_from_the_nearest_quarter_pixel()
-> Result<(), GlyphTestFailure> {
    let run = run_of(Bar::WIDE, GlyphMaskKind::Grayscale, [2.6, 5.0])?;
    let drawn = glyphs_drawn(AffineTransform::IDENTITY, run)?;
    let expected = outline_filled(
        AffineTransform::IDENTITY,
        Bar::WIDE.outline_at(GLYPH_SIZE, [2.5, 5.0])?,
    )?;
    assert!(largest_channel_difference(&drawn, &expected) <= HALF_A_LEVEL_OF_AN_EIGHT_BIT_MASK);
    Ok(())
}

#[test]
fn a_scaled_run_draws_each_glyph_at_its_device_size_from_the_nearest_quarter_pixel()
-> Result<(), GlyphTestFailure> {
    let run = run_of(Bar::WIDE, GlyphMaskKind::Grayscale, [1.3, 8.0])?;
    let drawn = glyphs_drawn(AffineTransform::scale(2.0, 2.0)?, run)?;
    let expected = outline_filled(
        AffineTransform::IDENTITY,
        Bar::WIDE.outline_at(2.0 * GLYPH_SIZE, [2.5, 16.0])?,
    )?;
    assert!(largest_channel_difference(&drawn, &expected) <= HALF_A_LEVEL_OF_AN_EIGHT_BIT_MASK);
    Ok(())
}

#[test]
fn a_rotated_or_skewed_run_covers_each_glyph_exactly_as_its_outline_path()
-> Result<(), GlyphTestFailure> {
    let place = AffineTransform::translation(8.0, 4.0)?;
    let rotated = place.concat(AffineTransform::rotation(0.5)?)?;
    let skewed = place.concat(AffineTransform::new([1.0, 0.0, 0.4, 1.0, 0.0, 0.0])?)?;
    for transform in [rotated, skewed] {
        let run = run_of(Bar::WIDE, GlyphMaskKind::Grayscale, [2.25, 6.0])?;
        let drawn = glyphs_drawn(transform, run)?;
        let expected = outline_filled(
            transform.concat(AffineTransform::translation(2.25, 6.0)?)?,
            Bar::WIDE.outline_at(GLYPH_SIZE, [0.0, 0.0])?,
        )?;
        assert_eq!(drawn, expected);
    }
    Ok(())
}

#[test]
fn a_run_on_whole_pixels_draws_glyphs_a_quarter_pixel_apart_alike() -> Result<(), GlyphTestFailure>
{
    let drawn_at = |positioning, x| {
        let run = run_positioned(
            positioning,
            Bar::WIDE,
            GlyphMaskKind::Grayscale,
            &[[x, 5.0]],
        )?;
        glyphs_drawn(AffineTransform::IDENTITY, run)
    };
    let whole = GlyphPositioning::WholePixel;
    assert_eq!(drawn_at(whole, 2.0)?, drawn_at(whole, 2.25)?);
    let quarter = GlyphPositioning::QuarterPixel;
    assert_ne!(drawn_at(quarter, 2.0)?, drawn_at(quarter, 2.25)?);
    Ok(())
}

#[test]
fn a_run_reaching_far_beyond_the_largest_framebuffer_draws_the_glyphs_inside_the_target()
-> Result<(), GlyphTestFailure> {
    let far = -4.0 * f64::from(lavashell_draw::LARGEST_FRAMEBUFFER_PX);
    let near_alone = run_of(Bar::WIDE, GlyphMaskKind::Grayscale, [3.0, 5.0])?;
    let with_far = run_positioned(
        GlyphPositioning::QuarterPixel,
        Bar::WIDE,
        GlyphMaskKind::Grayscale,
        &[[far, 5.0], [3.0, 5.0]],
    )?;
    assert_eq!(
        glyphs_drawn(AffineTransform::IDENTITY, with_far)?,
        glyphs_drawn(AffineTransform::IDENTITY, near_alone)?
    );
    Ok(())
}

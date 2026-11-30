// SPDX-License-Identifier: GPL-3.0-only
use super::{ColorEvent, ColorFill, ColorGlyphDrawing, geometry};
use crate::error::ColorGlyphError;
use crate::glyph_masks::{outline_elements, path_of};
use lavashell_draw::{
    AffineTransform, BlendMode, Clip, ClipShape, ClipSide, FillRule, PathData, PixelRect,
    VectorPoint,
};
use skrifa::GlyphId;
use skrifa::font::Font;
use skrifa::font::glyph::color::{Brush, Color, ColorGlyph, CompositeMode, PaintSink};
use skrifa::raw::types::{BoundingBox, Matrix};
use std::sync::Arc;

pub(super) struct ColorGlyphPainter<'f> {
    font: &'f Font,
    palette: &'f [Color],
    events: Vec<ColorEvent>,
    failure: Option<ColorGlyphError>,
}

pub(crate) fn paint_color_glyph(
    font: &Font,
    glyph: &ColorGlyph<'_>,
    pen: VectorPoint,
    pixels_per_unit: f64,
) -> Result<ColorGlyphDrawing, ColorGlyphError> {
    let palette = (font.palettes().get(0)).map_or(&[][..], |palette| palette.colors());
    let mut painter = ColorGlyphPainter::new(font, palette);
    let unreadable = |source| ColorGlyphError::Paint { source };
    glyph.paint(&mut painter).map_err(unreadable)?;
    let extents = glyph.extents().map_err(unreadable)?;
    let to_device = AffineTransform::new([
        pixels_per_unit,
        0.0,
        0.0,
        -pixels_per_unit,
        pen.x(),
        pen.y(),
    ])
    .map_err(geometry)?;
    let [left, top, width, height] = [
        extents.x_bearing,
        extents.y_bearing,
        extents.width,
        extents.height,
    ]
    .map(f64::from);
    let ink = PixelRect::from_edges(left, top - height, left + width, top).map_err(geometry)?;
    painter.into_drawing(to_device, ink)
}

impl<'f> ColorGlyphPainter<'f> {
    pub fn new(font: &'f Font, palette: &'f [Color]) -> Self {
        Self {
            font,
            palette,
            events: Vec::new(),
            failure: None,
        }
    }

    pub fn into_drawing(
        self,
        to_device: AffineTransform,
        ink: PixelRect,
    ) -> Result<ColorGlyphDrawing, ColorGlyphError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        let device = to_device.transform_rect_bounds(ink).map_err(geometry)?;
        let covered = device.covered_pixels();
        let with_a_pixel_around = PixelRect::from_edges(
            covered.min_x() - 1.0,
            covered.min_y() - 1.0,
            covered.max_x() + 1.0,
            covered.max_y() + 1.0,
        )
        .map_err(geometry)?;
        let area = (to_device.inverse())
            .and_then(|to_units| to_units.transform_rect_bounds(with_a_pixel_around))
            .map_err(geometry)?;
        Ok(ColorGlyphDrawing {
            events: self.events,
            to_device,
            area,
        })
    }

    fn push(&mut self, event: Result<ColorEvent, ColorGlyphError>) {
        match event {
            Ok(event) => self.events.push(event),
            Err(failure) => {
                let _first_failure_is_kept = self.failure.get_or_insert(failure);
            }
        }
    }
}

impl PaintSink for ColorGlyphPainter<'_> {
    fn push_transform(&mut self, transform: Matrix<f32>) {
        let Matrix {
            xx,
            yx,
            xy,
            yy,
            dx,
            dy,
        } = transform;
        let moved = AffineTransform::new([xx, yx, xy, yy, dx, dy].map(f64::from));
        self.push(moved.map(ColorEvent::Transform).map_err(geometry));
    }

    fn pop_transform(&mut self) {
        self.events.push(ColorEvent::Pop);
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        let clip = clip_outline(self.font, glyph.to_u32()).map(|path| {
            ColorEvent::Clip(Clip {
                shape: ClipShape::Path {
                    path: Arc::new(path),
                    rule: FillRule::NonZero,
                },
                side: ClipSide::Inside,
            })
        });
        self.push(clip);
    }

    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let BoundingBox {
            x_min,
            y_min,
            x_max,
            y_max,
        } = clip_box;
        let [x_min, y_min, x_max, y_max] = [x_min, y_min, x_max, y_max].map(f64::from);
        let rect = PixelRect::from_edges(x_min, y_min, x_max, y_max);
        self.push(
            rect.map(|rect| ColorEvent::Clip(rect.into()))
                .map_err(geometry),
        );
    }

    fn pop_clip(&mut self) {
        self.events.push(ColorEvent::Pop);
    }

    fn fill(&mut self, brush: Brush<'_>) {
        self.push(ColorFill::of(&brush, self.palette).map(ColorEvent::Fill));
    }

    fn push_layer(&mut self, composite_mode: CompositeMode) {
        self.push(blend_of(composite_mode).map(ColorEvent::Layer));
    }

    fn pop_layer(&mut self) {
        self.events.push(ColorEvent::Pop);
    }
}

fn clip_outline(font: &Font, glyph: u32) -> Result<PathData, ColorGlyphError> {
    let elements = outline_elements(font, glyph, None)
        .map_err(|source| ColorGlyphError::DrawClipOutline { glyph, source })?
        .ok_or(ColorGlyphError::MissingClipOutline { glyph })?;
    path_of(&elements, |x, y| {
        VectorPoint::new(f64::from(x), f64::from(y))
    })
    .map_err(geometry)
}

const fn blend_of(mode: CompositeMode) -> Result<BlendMode, ColorGlyphError> {
    Ok(match mode {
        CompositeMode::Clear => BlendMode::Clear,
        CompositeMode::Src => BlendMode::Src,
        CompositeMode::Dest => BlendMode::Dst,
        CompositeMode::SrcOver => BlendMode::SrcOver,
        CompositeMode::DestOver => BlendMode::DstOver,
        CompositeMode::SrcIn => BlendMode::SrcIn,
        CompositeMode::DestIn => BlendMode::DstIn,
        CompositeMode::SrcOut => BlendMode::SrcOut,
        CompositeMode::DestOut => BlendMode::DstOut,
        CompositeMode::SrcAtop => BlendMode::SrcAtop,
        CompositeMode::DestAtop => BlendMode::DstAtop,
        CompositeMode::Xor => BlendMode::Xor,
        CompositeMode::Plus => BlendMode::Plus,
        CompositeMode::Screen => BlendMode::Screen,
        CompositeMode::Overlay => BlendMode::Overlay,
        CompositeMode::Darken => BlendMode::Darken,
        CompositeMode::Lighten => BlendMode::Lighten,
        CompositeMode::ColorDodge => BlendMode::ColorDodge,
        CompositeMode::ColorBurn => BlendMode::ColorBurn,
        CompositeMode::HardLight => BlendMode::HardLight,
        CompositeMode::SoftLight => BlendMode::SoftLight,
        CompositeMode::Difference => BlendMode::Difference,
        CompositeMode::Exclusion => BlendMode::Exclusion,
        CompositeMode::Multiply => BlendMode::Multiply,
        CompositeMode::HslHue => BlendMode::Hue,
        CompositeMode::HslSaturation => BlendMode::Saturation,
        CompositeMode::HslColor => BlendMode::Color,
        CompositeMode::HslLuminosity => BlendMode::Luminosity,
        CompositeMode::Unknown => return Err(ColorGlyphError::UnknownCompositeMode),
    })
}

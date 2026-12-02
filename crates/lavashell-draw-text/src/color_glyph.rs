// SPDX-License-Identifier: GPL-3.0-only
mod fill;
mod paint;

use crate::error::ColorGlyphError;
use fill::ColorFill;
use lavashell_draw::{
    AffineTransform, BlendMode, Clip, DrawError, Group, LeafDraft, PixelRect, RoundedRect,
    UnitInterval, WorkingColor,
};
pub(crate) use paint::paint_color_glyph;
use std::slice::Iter;

pub struct ColorGlyphDrawing {
    events: Vec<ColorEvent>,
    to_device: AffineTransform,
    area: PixelRect,
}

enum ColorEvent {
    Transform(AffineTransform),
    Clip(Clip),
    Layer(BlendMode),
    Pop,
    Fill(ColorFill),
}

impl ColorGlyphDrawing {
    pub fn record(&self, foreground: WorkingColor, leaf: &mut LeafDraft) -> Result<(), DrawError> {
        let mut recorded = Ok(());
        leaf.transformed(self.to_device, |glyph| {
            recorded = record_scope(&mut self.events.iter(), glyph, self.area, foreground);
        });
        recorded
    }
}

fn record_scope(
    events: &mut Iter<'_, ColorEvent>,
    leaf: &mut LeafDraft,
    area: PixelRect,
    foreground: WorkingColor,
) -> Result<(), DrawError> {
    while let Some(event) = events.next() {
        let mut inside = Ok(());
        match event {
            ColorEvent::Pop => return Ok(()),
            ColorEvent::Fill(fill) => {
                leaf.fill_rounded_rect(RoundedRect::sharp(area), fill.paint(foreground)?);
            }
            ColorEvent::Transform(transform) => {
                let moved = transform.inverse()?.transform_rect_bounds(area)?;
                leaf.transformed(*transform, |moved_leaf| {
                    inside = record_scope(events, moved_leaf, moved, foreground);
                });
            }
            ColorEvent::Clip(clip) => leaf.clipped(clip.clone(), |clipped| {
                inside = record_scope(events, clipped, area, foreground);
            }),
            ColorEvent::Layer(blend) => {
                let layer = Group {
                    blend: *blend,
                    ..Group::with_opacity(UnitInterval::ONE)
                };
                leaf.grouped(layer, |layered| {
                    inside = record_scope(events, layered, area, foreground);
                });
            }
        }
        inside?;
    }
    Ok(())
}

fn geometry(source: impl Into<DrawError>) -> ColorGlyphError {
    ColorGlyphError::Geometry {
        source: source.into(),
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::brush::paint;
use super::silhouette::{Silhouette, outline_stroke};
use super::{BridgeError, Recording, rounded_rect};
use lavashell_core::prelude::{BorderPlacement, Dp, Stroke};
use lavashell_core::shape::{RoundedRect, Shape};
use lavashell_draw::{ClipSide, LeafDraft, Paint, PositiveScalar};
use std::ops::Range;

pub(super) fn record(
    recording: &Recording<'_>,
    shape: &Shape,
    stroke: &Stroke,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let Some(paint) = paint(&stroke.brush)? else {
        return Ok(());
    };
    let Range { start, end } = stroke.distances();
    match shape {
        Shape::Rounded(shape) => fill_between(shape.outset(end), shape.outset(start), paint, leaf),
        Shape::Hollow(_) | Shape::Contour(_) | Shape::Union(_) => {
            along_outline(recording, shape, stroke, paint, leaf)
        }
    }
}

fn along_outline(
    recording: &Recording<'_>,
    shape: &Shape,
    stroke: &Stroke,
    paint: Paint,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let width = stroke.width.get().get();
    if width == 0.0 {
        return Ok(());
    }
    let silhouette = Silhouette::of(shape, recording)?;
    let side = match stroke.placement {
        BorderPlacement::Inside => Some(ClipSide::Inside),
        BorderPlacement::Center => None,
        BorderPlacement::Outside => Some(ClipSide::Outside),
    };
    let swept = outline_stroke(PositiveScalar::new(match side {
        Some(_) => 2.0 * width,
        None => width,
    })?);
    let stroked = |stroked: &mut LeafDraft| silhouette.stroke(swept, paint, stroked);
    match side {
        Some(side) => leaf.clipped(silhouette.clip(side), stroked),
        None => stroked(leaf),
    }
    Ok(())
}

fn fill_between(
    outer: RoundedRect,
    inner: RoundedRect,
    paint: Paint,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let outer_shape = rounded_rect(outer)?;
    if inner.rect.width <= Dp::ZERO || inner.rect.height <= Dp::ZERO {
        leaf.fill_rounded_rect(outer_shape, paint);
    } else {
        leaf.fill_band(outer_shape, rounded_rect(inner)?, paint);
    }
    Ok(())
}

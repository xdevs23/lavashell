// SPDX-License-Identifier: GPL-3.0-only
use super::silhouette::{Silhouette, Spread};
use super::{BridgeError, Recording, rounded_rect, working_color};
use lavashell_core::prelude::{Dp, Shadow};
use lavashell_core::shape::{RoundedRect as SceneRoundedRect, Shape};
use lavashell_draw::{
    AffineTransform, BlendMode, Clip, ClipShape, ClipSide, Group, LeafDraft, LinearRec2020, Paint,
    PositiveScalar, RoundedRect, RoundedShadow, ShadowInterior, UnitInterval, WorkingColor,
};

pub(super) fn record(
    recording: &Recording<'_>,
    shape: &Shape,
    shadow: Shadow,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    match shape {
        Shape::Rounded(shape) if shadow.inset => inset(*shape, shadow, leaf),
        Shape::Rounded(shape) => outer(*shape, shadow, leaf),
        Shape::Hollow(_) | Shape::Contour(_) | Shape::Union(_) => {
            blurred_silhouette(recording, shape, shadow, leaf)
        }
    }
}

fn blurred_silhouette(
    recording: &Recording<'_>,
    shape: &Shape,
    shadow: Shadow,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let silhouette = Silhouette::of(shape, recording)?;
    let offset = shadow.offset.get();
    let moved = AffineTransform::translation(offset.x.get(), offset.y.get())?;
    let sigma = shadow.blur.get().get();
    let blurred = Group {
        blur: (sigma > 0.0)
            .then(|| PositiveScalar::new(recording.device_pixels(sigma)))
            .transpose()?,
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let paint = Paint::solid(working_color(shadow.color)?);
    let spread = shadow.spread.get().get();
    if shadow.inset {
        let hole = Spread::by(-spread)?;
        let area = RoundedRect::sharp(silhouette.bounds()?);
        let cut = Group {
            blend: BlendMode::DstOut,
            ..blurred
        };
        let opaque = Paint::solid(WorkingColor::new(LinearRec2020::BLACK, UnitInterval::ONE));
        leaf.clipped(silhouette.clip(ClipSide::Inside), |inside| {
            inside.grouped(Group::with_opacity(UnitInterval::ONE), |shadowed| {
                shadowed.fill_rounded_rect(area, paint);
                shadowed.grouped(cut, |cut| {
                    cut.transformed(moved, |cast| silhouette.fill_spread(&hole, opaque, cast));
                });
            });
        });
    } else {
        let caster = Spread::by(spread)?;
        leaf.clipped(silhouette.clip(ClipSide::Outside), |outside| {
            outside.grouped(blurred, |shadow| {
                shadow.transformed(moved, |cast| silhouette.fill_spread(&caster, paint, cast));
            });
        });
    }
    Ok(())
}

fn outer(shape: SceneRoundedRect, shadow: Shadow, leaf: &mut LeafDraft) -> Result<(), BridgeError> {
    let Some(caster) = cast_by(shape, shadow, shadow.spread.get())? else {
        return Ok(());
    };
    let color = working_color(shadow.color)?;
    let outside = Clip {
        shape: ClipShape::RoundedRect(rounded_rect(shape)?),
        side: ClipSide::Outside,
    };
    let sigma = sigma_of(shadow)?;
    leaf.clipped(outside, |outside| blur(caster, sigma, color, outside));
    Ok(())
}

fn inset(shape: SceneRoundedRect, shadow: Shadow, leaf: &mut LeafDraft) -> Result<(), BridgeError> {
    let inside = rounded_rect(shape)?;
    let paint = Paint::solid(working_color(shadow.color)?);
    let Some(hole) = cast_by(shape, shadow, -shadow.spread.get())? else {
        leaf.fill_rounded_rect(inside, paint);
        return Ok(());
    };
    let cut = Group {
        blend: BlendMode::DstOut,
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let opaque = WorkingColor::new(LinearRec2020::BLACK, UnitInterval::ONE);
    let sigma = sigma_of(shadow)?;
    leaf.clipped(inside, |clipped| {
        clipped.grouped(Group::with_opacity(UnitInterval::ONE), |shadowed| {
            shadowed.fill_rounded_rect(inside, paint);
            shadowed.grouped(cut, |cut| blur(hole, sigma, opaque, cut));
        });
    });
    Ok(())
}

fn sigma_of(shadow: Shadow) -> Result<Option<PositiveScalar>, BridgeError> {
    let sigma = shadow.blur.get().get();
    Ok((sigma > 0.0)
        .then(|| PositiveScalar::new(sigma))
        .transpose()?)
}

fn cast_by(
    shape: SceneRoundedRect,
    shadow: Shadow,
    spread: Dp,
) -> Result<Option<RoundedRect>, BridgeError> {
    let caster = shape.translated(shadow.offset.get()).outset(spread);
    if caster.rect.width <= Dp::ZERO || caster.rect.height <= Dp::ZERO {
        return Ok(None);
    }
    Ok(Some(rounded_rect(caster)?))
}

fn blur(
    caster: RoundedRect,
    sigma: Option<PositiveScalar>,
    color: WorkingColor,
    leaf: &mut LeafDraft,
) {
    match sigma {
        Some(sigma) => leaf.rounded_shadow(RoundedShadow {
            caster,
            sigma,
            color,
            interior: ShadowInterior::Drawn,
        }),
        None => leaf.fill_rounded_rect(caster, Paint::solid(color)),
    }
}

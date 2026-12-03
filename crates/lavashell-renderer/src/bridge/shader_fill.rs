// SPDX-License-Identifier: GPL-3.0-only
use super::{BridgeError, Recording, rounded_rect};
use lavashell_core::prelude::{Rect, ShaderFill};
use lavashell_core::shape::RoundedRect;
use lavashell_draw::{AffineTransform, LeafDraft};

pub(super) fn record(
    recording: &Recording<'_>,
    shape: RoundedRect,
    fill: &ShaderFill,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let size = shape.rect.size();
    let call = (recording.shader_fills()).program_call(fill, size)?;
    let region = rounded_rect(RoundedRect::new(Rect::from_size(size), shape.corners))?;
    let origin = shape.rect.origin();
    let placed = AffineTransform::translation(origin.x.get(), origin.y.get())?;
    leaf.transformed(placed, |placed| placed.run_program(region, call));
    Ok(())
}

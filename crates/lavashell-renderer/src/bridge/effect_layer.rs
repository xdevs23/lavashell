// SPDX-License-Identifier: GPL-3.0-only
use super::{BridgeError, Recording, blend_mode, pixel_rect};
use lavashell_core::prelude::{BlendMode, Rect, SourceFilter};
use lavashell_core::units::{Dp, NonNegativeDp};
use lavashell_draw::{Group, LeafDraft, PositiveScalar, UnitInterval};

pub(super) fn record(
    recording: &Recording<'_>,
    bounds: Rect,
    blend: BlendMode,
    blur: NonNegativeDp,
    filter: Option<&SourceFilter>,
    leaf: &mut LeafDraft,
    inside: impl FnOnce(&mut LeafDraft),
) -> Result<(), BridgeError> {
    let program = (filter)
        .map(|filter| recording.source_filters().program_call(filter))
        .transpose()?;
    let reach = filter.map_or(Dp::ZERO, |filter| filter.outset.get());
    let bounds = pixel_rect(bounds.outset(reach))?;
    let sigma = blur.get().get();
    let blur = (sigma > 0.0)
        .then(|| PositiveScalar::new(recording.device_pixels(sigma)))
        .transpose()?;
    let group = Group {
        opacity: UnitInterval::ONE,
        blend: blend_mode(blend),
        blur,
        program,
    };
    leaf.grouped(group, |layer| layer.clipped(bounds, inside));
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::{BridgeError, pixel_rect};
use lavashell_core::prelude::Rect;
use lavashell_draw::LeafDraft;

pub(super) fn record(
    alpha: f64,
    bounds: Rect,
    leaf: &mut LeafDraft,
    inside: impl FnOnce(&mut LeafDraft),
) -> Result<(), BridgeError> {
    let bounds = pixel_rect(bounds)?;
    super::opacity::record(alpha, leaf, |group| group.clipped(bounds, inside))
}

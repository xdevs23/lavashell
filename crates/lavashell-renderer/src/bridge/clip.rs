// SPDX-License-Identifier: GPL-3.0-only
use super::{BridgeError, clip_rect};
use lavashell_core::prelude::Rect;
use lavashell_core::shape::{Corners, Radius};
use lavashell_draw::LeafDraft;

pub(super) fn record(
    rect: Rect,
    corners: Corners<Radius>,
    leaf: &mut LeafDraft,
    inside: impl FnOnce(&mut LeafDraft),
) -> Result<(), BridgeError> {
    leaf.clipped(clip_rect(rect, corners)?, inside);
    Ok(())
}

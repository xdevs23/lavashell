// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use lavashell_core::scene::fade_of_opacity;
use lavashell_draw::{Group, LeafDraft, UnitInterval};

pub(crate) fn record(
    alpha: f64,
    leaf: &mut LeafDraft,
    inside: impl FnOnce(&mut LeafDraft),
) -> Result<(), BridgeError> {
    match fade_of_opacity(alpha) {
        Some(fade) => leaf.grouped(Group::with_opacity(UnitInterval::new(fade)?), inside),
        None => inside(leaf),
    }
    Ok(())
}

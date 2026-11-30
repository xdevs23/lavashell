// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use crate::text::ScopeTarget;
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

pub(crate) fn scope_target(alpha: f64) -> ScopeTarget {
    fade_of_opacity(alpha).map_or(ScopeTarget::Destination, |_fade| ScopeTarget::OwnLayer)
}

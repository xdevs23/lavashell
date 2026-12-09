// SPDX-License-Identifier: GPL-3.0-only
use super::GuestDetached;
use lavashell_actor::{Merge, MergeEffect};
use lavashell_core::input_method::TextSession;
use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    InputVerdict, RefreshConfig, SceneElement, SceneRevision, UpdateBase,
};

pub(super) enum Arrival {
    Scene(ArrivedScene),
    Verdict(InputVerdict),
    Cursor(Cursor),
    TextSession(Option<TextSession>),
    Refresh(RefreshConfig),
    Detached(GuestDetached),
}

pub(super) struct ArrivedScene {
    pub(super) revision: SceneRevision,
    pub(super) base: UpdateBase<SceneRevision>,
    pub(super) elements: Vec<SceneElement>,
}

impl Merge for Arrival {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

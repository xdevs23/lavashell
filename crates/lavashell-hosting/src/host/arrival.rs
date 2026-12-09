// SPDX-License-Identifier: GPL-3.0-only
use super::GuestDetached;
use lavashell_actor::{Merge, MergeEffect};
use lavashell_core::input_method::TextSession;
use lavashell_core::ui::NodeId;
use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityRevision, GuestDevice, InputVerdict, Present, RecolorSurface,
    RefreshSetting, SceneElement, SceneRevision, SurfaceId, SurfaceRequest, UpdateBase,
};

pub(super) enum Arrival {
    Scene(ArrivedScene),
    Accessibility(ArrivedAccessibility),
    Verdict(InputVerdict),
    Cursor(Cursor),
    TextSession(Option<TextSession>),
    Refresh(RefreshSetting),
    Device(GuestDevice),
    RequestSurface(SurfaceRequest),
    Present(Present),
    RecolorSurface(RecolorSurface),
    DestroySurface(SurfaceId),
    Detached(GuestDetached),
}

pub(super) struct ArrivedScene {
    pub(super) revision: SceneRevision,
    pub(super) base: UpdateBase<SceneRevision>,
    pub(super) elements: Vec<SceneElement>,
}

pub(super) struct ArrivedAccessibility {
    pub(super) revision: AccessibilityRevision,
    pub(super) base: UpdateBase<AccessibilityRevision>,
    pub(super) root: NodeId,
    pub(super) focus: Option<NodeId>,
    pub(super) changes: Vec<AccessibilityChange>,
}

impl Merge for Arrival {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

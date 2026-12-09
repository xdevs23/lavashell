// SPDX-License-Identifier: GPL-3.0-only

use crate::{GuestList, GuestMessage, HostMessage, ListRevision, RefreshTarget};
use lavashell_actor::{Merge, MergeEffect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostMessageKey {
    Viewport,
    Facts,
    FrameDue(RefreshTarget),
    Presented(RefreshTarget),
    Pull(GuestList),
}

impl Merge for HostMessage {
    type Key = HostMessageKey;

    fn effect(&self) -> MergeEffect<HostMessageKey> {
        match self {
            Self::Viewport(_) => MergeEffect::Overwrites(HostMessageKey::Viewport),
            Self::Facts(_) => MergeEffect::Overwrites(HostMessageKey::Facts),
            Self::FrameDue(due) => MergeEffect::Overwrites(HostMessageKey::FrameDue(due.target)),
            Self::Presented(presented) => {
                MergeEffect::Overwrites(HostMessageKey::Presented(presented.target))
            }
            Self::Pull(pull) => MergeEffect::Overwrites(HostMessageKey::Pull(pull.list)),
            Self::Input(_)
            | Self::Text(_)
            | Self::Surface(_)
            | Self::Released(_)
            | Self::Accessibility(_)
            | Self::SurfaceLost(_) => MergeEffect::Appends,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuestOutgoing {
    Message(GuestMessage),
    List(ListRevision),
}

impl ListRevision {
    const fn list(self) -> GuestList {
        match self {
            Self::Scene(_) => GuestList::Scene,
            Self::Accessibility(_) => GuestList::Accessibility,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuestOutgoingKey {
    Device,
    Refresh(RefreshTarget),
    Cursor,
    TextSession,
    Focus,
    PreferredSize,
    List(GuestList),
}

impl Merge for GuestOutgoing {
    type Key = GuestOutgoingKey;

    fn effect(&self) -> MergeEffect<GuestOutgoingKey> {
        match self {
            Self::Message(message) => message_effect(message),
            Self::List(revision) => {
                MergeEffect::Overwrites(GuestOutgoingKey::List(revision.list()))
            }
        }
    }
}

fn message_effect(message: &GuestMessage) -> MergeEffect<GuestOutgoingKey> {
    match message {
        GuestMessage::Device(_) => MergeEffect::Overwrites(GuestOutgoingKey::Device),
        GuestMessage::SetRefresh(setting) => {
            MergeEffect::Overwrites(GuestOutgoingKey::Refresh(setting.target))
        }
        GuestMessage::Cursor(_) => MergeEffect::Overwrites(GuestOutgoingKey::Cursor),
        GuestMessage::TextSession(_) => MergeEffect::Overwrites(GuestOutgoingKey::TextSession),
        GuestMessage::Focus(_) => MergeEffect::Overwrites(GuestOutgoingKey::Focus),
        GuestMessage::PreferredSize(_) => MergeEffect::Overwrites(GuestOutgoingKey::PreferredSize),
        GuestMessage::RequestSurface(_)
        | GuestMessage::Present(_)
        | GuestMessage::RecolorSurface(_)
        | GuestMessage::DestroySurface(_)
        | GuestMessage::InputVerdict(_) => MergeEffect::Appends,
    }
}

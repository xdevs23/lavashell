// SPDX-License-Identifier: GPL-3.0-only

use crate::{GuestList, GuestMessage, HostMessage, ListRevision};
use lavashell_actor::{Merge, MergeEffect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostMessageKey {
    Viewport,
    Facts,
    Pull(GuestList),
}

impl Merge for HostMessage {
    type Key = HostMessageKey;

    fn effect(&self) -> MergeEffect<HostMessageKey> {
        match self {
            Self::Viewport(_) => MergeEffect::Overwrites(HostMessageKey::Viewport),
            Self::Facts(_) => MergeEffect::Overwrites(HostMessageKey::Facts),
            Self::Pull(pull) => MergeEffect::Overwrites(HostMessageKey::Pull(pull.list)),
            Self::Input(_) | Self::Text(_) | Self::PictureSurface(_) => MergeEffect::Appends,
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
        GuestMessage::Cursor(_) => MergeEffect::Overwrites(GuestOutgoingKey::Cursor),
        GuestMessage::TextSession(_) => MergeEffect::Overwrites(GuestOutgoingKey::TextSession),
        GuestMessage::Focus(_) => MergeEffect::Overwrites(GuestOutgoingKey::Focus),
        GuestMessage::PreferredSize(_) => MergeEffect::Overwrites(GuestOutgoingKey::PreferredSize),
        GuestMessage::RequestPictureSurface(_)
        | GuestMessage::PictureDrawn(_)
        | GuestMessage::ReleasePicture(_) => MergeEffect::Appends,
    }
}

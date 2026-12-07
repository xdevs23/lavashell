// SPDX-License-Identifier: GPL-3.0-only

use crate::messages::list::ListHead;
use crate::{
    AccessibilityHead, AttachmentIndex, GuestDevice, InputVerdict, ListRead, Present,
    RecolorSurface, RefreshSetting, SceneHead, SurfaceId, SurfaceRequest,
};
use lavashell_core::geometry::NonNegativeSize;
use lavashell_core::input_method::TextSession;
use lavashell_core::view::Cursor;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GuestMessage {
    Device(GuestDevice),
    RequestSurface(SurfaceRequest),
    SetRefresh(RefreshSetting),
    Present(Present),
    RecolorSurface(RecolorSurface),
    DestroySurface(SurfaceId),
    InputVerdict(InputVerdict),
    Cursor(Cursor),
    TextSession(Option<TextSession>),
    Focus(FocusRequest),
    PreferredSize(NonNegativeSize),
}

impl GuestMessage {
    pub(crate) const MOST_ATTACHMENTS: usize = Present::MOST_ATTACHMENTS;

    pub fn attachments(&self) -> impl Iterator<Item = AttachmentIndex> {
        let ready = match self {
            Self::Present(present) => present.ready,
            Self::Device(_)
            | Self::RequestSurface(_)
            | Self::SetRefresh(_)
            | Self::RecolorSurface(_)
            | Self::DestroySurface(_)
            | Self::InputVerdict(_)
            | Self::Cursor(_)
            | Self::TextSession(_)
            | Self::Focus(_)
            | Self::PreferredSize(_) => None,
        };
        ready.into_iter()
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum FocusRequest {
        Take,
        Release,
    }

    pub const ALL;
}

#[derive(Serialize, Deserialize)]
pub(crate) enum GuestHead {
    Message(GuestMessage),
    Scene(ListHead<SceneHead>),
    Accessibility(ListHead<AccessibilityHead>),
}

pub enum GuestRead {
    Message(GuestMessage),
    Scene(ListRead<SceneHead>),
    Accessibility(ListRead<AccessibilityHead>),
}

impl GuestRead {
    pub(crate) const MOST_ATTACHMENTS: usize = GuestMessage::MOST_ATTACHMENTS;

    pub fn attachments(&self) -> impl Iterator<Item = AttachmentIndex> {
        let message = match self {
            Self::Message(message) => Some(message),
            Self::Scene(_) | Self::Accessibility(_) => None,
        };
        message.into_iter().flat_map(GuestMessage::attachments)
    }
}

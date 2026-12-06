// SPDX-License-Identifier: GPL-3.0-only

use crate::messages::list::ListHead;
use crate::{AccessibilityHead, DrawnPicture, ListRead, PictureId, SceneHead, SurfaceRequest};
use lavashell_core::geometry::NonNegativeSize;
use lavashell_core::input_method::TextSession;
use lavashell_core::view::Cursor;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GuestMessage {
    RequestPictureSurface(SurfaceRequest),
    PictureDrawn(DrawnPicture),
    ReleasePicture(PictureId),
    Cursor(Cursor),
    TextSession(Option<TextSession>),
    Focus(FocusRequest),
    PreferredSize(NonNegativeSize),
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

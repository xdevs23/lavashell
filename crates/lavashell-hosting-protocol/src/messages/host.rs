// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    AccessibilityControl, AttachmentIndex, ForwardedInput, FrameDue, Presented, Released,
    SurfaceAnswer, SurfaceId,
};
use lavashell_core::geometry::{NonNegativeInsets, NonNegativeSize};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{ContrastPreference, MotionPreference, TextScaling};
use lavashell_core::units::Density;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum HostMessage {
    Viewport(GuestViewport),
    Facts(HostFacts),
    Input(ForwardedInput),
    Text(TextInput),
    Surface(SurfaceAnswer),
    Released(Released),
    FrameDue(FrameDue),
    Presented(Presented),
    Pull(ListPull),
    Accessibility(AccessibilityControl),
    SurfaceLost(SurfaceId),
}

impl HostMessage {
    pub(crate) const MOST_ATTACHMENTS: usize =
        if SurfaceAnswer::MOST_ATTACHMENTS > Released::MOST_ATTACHMENTS {
            SurfaceAnswer::MOST_ATTACHMENTS
        } else {
            Released::MOST_ATTACHMENTS
        };

    pub fn attachments(&self) -> impl Iterator<Item = AttachmentIndex> + '_ {
        let (answer, released) = match self {
            Self::Surface(answer) => (Some(answer), None),
            Self::Released(released) => (None, released.after),
            Self::Viewport(_)
            | Self::Facts(_)
            | Self::Input(_)
            | Self::Text(_)
            | Self::FrameDue(_)
            | Self::Presented(_)
            | Self::Pull(_)
            | Self::Accessibility(_)
            | Self::SurfaceLost(_) => (None, None),
        };
        (answer.into_iter())
            .flat_map(SurfaceAnswer::attachments)
            .chain(released)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuestViewport {
    pub size: NonNegativeSize,
    pub density: Density,
    pub insets: NonNegativeInsets,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostFacts {
    pub color_scheme: ColorScheme,
    pub motion: MotionPreference,
    pub text_scaling: TextScaling,
    pub layout_direction: LayoutDirection,
    pub scroll_physics: ScrollPhysics,
    pub contrast: ContrastPreference,
    pub reduced_transparency: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextInput {
    pub session: SessionId,
    pub command: TextCommand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPull {
    pub list: GuestList,
    pub count: u32,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum GuestList {
        Scene,
        Accessibility,
    }

    pub const ALL;
}

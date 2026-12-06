// SPDX-License-Identifier: GPL-3.0-only

use crate::SurfaceAnswer;
use lavashell_core::geometry::{NonNegativeInsets, NonNegativeSize};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{MotionPreference, TextScaling};
use lavashell_core::units::Density;
use lavashell_core::view::InputEvent;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum HostMessage {
    Viewport(GuestViewport),
    Facts(HostFacts),
    Input(InputEvent),
    Text(TextInput),
    PictureSurface(SurfaceAnswer),
    Pull(ListPull),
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

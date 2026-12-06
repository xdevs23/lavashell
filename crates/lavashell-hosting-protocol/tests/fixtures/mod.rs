// SPDX-License-Identifier: GPL-3.0-only

use lavashell_core::geometry::{Insets, NonNegativeInsets, NonNegativeSize, Point, Size};
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{MotionPreference, TextScaling};
use lavashell_core::units::{Density, Dp, NumberError};
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{GuestList, GuestViewport, HostFacts, HostMessage, ListPull};

pub fn viewport_of_width(width: f64) -> Result<HostMessage, NumberError> {
    Ok(HostMessage::Viewport(GuestViewport {
        size: NonNegativeSize::try_new(Size::new(Dp::new(width), Dp::new(240.0)))?,
        density: Density::ONE,
        insets: NonNegativeInsets::try_new(Insets {
            top: Dp::new(24.0),
            ..Insets::default()
        })?,
    }))
}

pub fn facts_in(color_scheme: ColorScheme) -> HostMessage {
    HostMessage::Facts(HostFacts {
        color_scheme,
        motion: MotionPreference::Reduced,
        text_scaling: TextScaling::default(),
        layout_direction: LayoutDirection::RightToLeft,
        scroll_physics: ScrollPhysics::AOSP_DEFAULT,
    })
}

pub fn pointer_move_to(x: f64) -> HostMessage {
    HostMessage::Input(InputEvent::Move(Point::new(Dp::new(x), Dp::new(12.0))))
}

pub fn pull(list: GuestList, count: u32) -> HostMessage {
    HostMessage::Pull(ListPull { list, count })
}

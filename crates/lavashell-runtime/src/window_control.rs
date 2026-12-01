// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::SurfaceId;
use lavashell_core::window::WindowGrab;
use lavashell_platform::{PointerPress, WindowControlRequest};

pub(crate) fn begin_window_grab(
    surface: SurfaceId,
    press: PointerPress,
    grab: WindowGrab,
) -> WindowControlRequest {
    match grab {
        WindowGrab::Move => WindowControlRequest::BeginMove { surface, press },
        WindowGrab::Resize(edge) => WindowControlRequest::BeginResize {
            surface,
            press,
            edge,
        },
    }
}

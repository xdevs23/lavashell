// SPDX-License-Identifier: GPL-3.0-only
use crate::surface_records::SurfaceRecords;
use lavashell_core::geometry::Point;
use lavashell_core::surface::SurfaceId;
use lavashell_core::window::WindowGrab;
use lavashell_platform::{PointerPress, WindowControlRequest};

pub(crate) fn begin_window_control(
    records: &SurfaceRecords,
    surface: SurfaceId,
    press: PointerPress,
    at: Point,
) -> Option<WindowControlRequest> {
    (records.window_grab_at(surface, at)).map(|grab| match grab {
        WindowGrab::Move => WindowControlRequest::BeginMove { surface, press },
        WindowGrab::Resize(edge) => WindowControlRequest::BeginResize {
            surface,
            press,
            edge,
        },
    })
}

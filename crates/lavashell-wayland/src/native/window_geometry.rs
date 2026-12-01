// SPDX-License-Identifier: GPL-3.0-only
use super::control::ControlError;
use crate::logical::round_to_i32;
use crate::sctk;
use lavashell_core::geometry::Rect;
use lavashell_core::surface::SurfaceChange;
use lavashell_core::units::Dp;
use num_traits::ToPrimitive;
use sctk::reexports::protocols::xdg::shell::client::xdg_surface::XdgSurface;

#[cfg(test)]
mod wire_tests;

pub(crate) struct WindowGeometryControl {
    proxy: XdgSurface,
}

#[derive(Clone, Copy)]
pub(super) struct ProtocolWindowGeometry {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl ProtocolWindowGeometry {
    fn new(bounds: Rect) -> Result<Self, ControlError> {
        let fit = || {
            let end = bounds.bottom_right();
            let (x, width) = protocol_span(bounds.x, end.x)?;
            let (y, height) = protocol_span(bounds.y, end.y)?;
            Some(Self {
                x,
                y,
                width,
                height,
            })
        };
        fit().ok_or(ControlError::WindowGeometry(bounds))
    }
}

fn protocol_span(start: Dp, end: Dp) -> Option<(i32, i32)> {
    (start < end).then_some(())?;
    let nearest = (round_to_i32(start)?, round_to_i32(end)?);
    let (first, last) = if nearest.0 < nearest.1 {
        nearest
    } else {
        (start.floor().get().to_i32()?, end.ceil().get().to_i32()?)
    };
    Some((first, last.checked_sub(first)?))
}

impl WindowGeometryControl {
    pub(crate) fn new(proxy: XdgSurface) -> Self {
        Self { proxy }
    }

    pub(super) fn request(
        change: &SurfaceChange,
    ) -> Result<Option<ProtocolWindowGeometry>, ControlError> {
        match change {
            SurfaceChange::WindowGeometry(bounds) => ProtocolWindowGeometry::new(*bounds).map(Some),
            SurfaceChange::InputRegion(_)
            | SurfaceChange::BlurRegion(_)
            | SurfaceChange::Panel(_)
            | SurfaceChange::Configure(_) => Ok(None),
        }
    }

    pub(super) fn send(&self, geometry: ProtocolWindowGeometry) {
        let ProtocolWindowGeometry {
            x,
            y,
            width,
            height,
        } = geometry;
        self.proxy.set_window_geometry(x, y, width, height);
    }
}

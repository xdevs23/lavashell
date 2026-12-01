// SPDX-License-Identifier: GPL-3.0-only
use super::{WindowControl, WindowGrab, WindowRequest, WindowState};
use crate::geometry::Point;
use crate::local::HostLocal;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DragRegionPress {
        DoublePress,
        Secondary,
        Tertiary,
    }

    pub const ALL;
}

static DOUBLE_PRESS_CONTROL: HostLocal<Option<WindowControl>> =
    HostLocal::new(|| Some(WindowControl::Maximize));
static SECONDARY_PRESS_CONTROL: HostLocal<Option<WindowControl>> =
    HostLocal::new(|| Some(WindowControl::WindowMenu));
static TERTIARY_PRESS_CONTROL: HostLocal<Option<WindowControl>> = HostLocal::new(|| None);

impl DragRegionPress {
    #[must_use]
    pub fn control(self) -> &'static HostLocal<Option<WindowControl>> {
        match self {
            Self::DoublePress => &DOUBLE_PRESS_CONTROL,
            Self::Secondary => &SECONDARY_PRESS_CONTROL,
            Self::Tertiary => &TERTIARY_PRESS_CONTROL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DragRegionAction {
    Grab(WindowGrab),
    Request(WindowRequest),
}

impl WindowControl {
    pub(crate) fn pressed_on_drag_region(
        self,
        window: WindowState,
        at: Point,
    ) -> Option<DragRegionAction> {
        let action = match self {
            Self::Maximize => Some(DragRegionAction::Request(WindowRequest::SetMaximized(
                !window.maximized,
            ))),
            Self::Minimize => Some(DragRegionAction::Request(WindowRequest::Minimize)),
            Self::Fullscreen => Some(DragRegionAction::Request(WindowRequest::SetFullscreen(
                !window.fullscreen,
            ))),
            Self::WindowMenu => Some(DragRegionAction::Request(WindowRequest::ShowMenu(at))),
            Self::Move => Some(DragRegionAction::Grab(WindowGrab::Move)),
            Self::Resize => None,
        };
        action.filter(|_| window.offers(self))
    }
}

#[cfg(test)]
mod tests;

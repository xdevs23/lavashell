// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::Point;
use crate::local::Local;
use crate::view::Cursor;
use lavashell_enum_values::enum_with_values;
use lavashell_enum_values::flag_set;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

flag_set!(
    pub enum Edge in Edges {
        Top => top,
        Right => right,
        Bottom => bottom,
        Left => left,
    }
    pub const ALL;
);

flag_set!(
    pub enum WindowControl in WindowCapabilities {
        Maximize => maximize,
        Minimize => minimize,
        Fullscreen => fullscreen,
        WindowMenu => window_menu,
        Move => move_,
        Resize => resize,
    }
    pub const ALL;
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowState {
    pub maximized: bool,
    pub fullscreen: bool,
    pub tiled: Edges,
    pub suspended: bool,
    pub capabilities: WindowCapabilities,
}

impl WindowState {
    #[must_use]
    pub fn floating(self) -> bool {
        !self.maximized && !self.fullscreen && self.tiled.is_empty()
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    pub enum ResizeEdge {
        Top,
        TopRight,
        Right,
        BottomRight,
        Bottom,
        BottomLeft,
        Left,
        TopLeft,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRegion {
    Drag,
    Resize(ResizeEdge),
}

impl WindowRegion {
    #[must_use]
    pub const fn required_control(self) -> WindowControl {
        match self {
            Self::Drag => WindowControl::Move,
            Self::Resize(_) => WindowControl::Resize,
        }
    }

    #[must_use]
    pub const fn cursor(self) -> Option<Cursor> {
        match self {
            Self::Drag => None,
            Self::Resize(edge) => Some(Cursor::Resize(edge)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowRequest {
    SetMaximized(bool),
    Minimize,
    SetFullscreen(bool),
    ShowMenu(Point),
    Close,
}

impl WindowRequest {
    #[must_use]
    pub const fn required_control(self) -> Option<WindowControl> {
        match self {
            Self::SetMaximized(_) => Some(WindowControl::Maximize),
            Self::Minimize => Some(WindowControl::Minimize),
            Self::SetFullscreen(_) => Some(WindowControl::Fullscreen),
            Self::ShowMenu(_) => Some(WindowControl::WindowMenu),
            Self::Close => None,
        }
    }

    #[must_use]
    pub fn control_missing_from(self, capabilities: WindowCapabilities) -> Option<WindowControl> {
        (self.required_control()).filter(|&control| !capabilities.contains(control))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WindowRequestRefusal {
    #[error("the compositor does not offer {0:?} for this window")]
    NotOffered(WindowControl),
    #[error("the window is closed")]
    WindowClosed,
}

#[derive(Debug, Default)]
pub struct WindowRequestQueue(Rc<RefCell<Vec<WindowRequest>>>);

impl WindowRequestQueue {
    #[must_use]
    pub fn handle(&self, state: WindowState) -> WindowHandle {
        WindowHandle {
            state,
            requests: Rc::downgrade(&self.0),
        }
    }

    #[must_use]
    pub fn take(&self) -> Vec<WindowRequest> {
        self.0.take()
    }
}

#[derive(Clone, Debug)]
pub struct WindowHandle {
    state: WindowState,
    requests: Weak<RefCell<Vec<WindowRequest>>>,
}

impl WindowHandle {
    #[must_use]
    pub const fn state(&self) -> WindowState {
        self.state
    }

    pub(crate) fn offers(&self, control: WindowControl) -> bool {
        self.state.capabilities.contains(control)
    }

    pub fn request(&self, request: WindowRequest) -> Result<(), WindowRequestRefusal> {
        if let Some(control) = request.control_missing_from(self.state.capabilities) {
            return Err(WindowRequestRefusal::NotOffered(control));
        }
        let requests = (self.requests.upgrade())
            .filter(|requests| !requests.borrow().contains(&WindowRequest::Close))
            .ok_or(WindowRequestRefusal::WindowClosed)?;
        requests.borrow_mut().push(request);
        Ok(())
    }
}

impl PartialEq for WindowHandle {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state
    }
}

pub static WINDOW: Local<Option<WindowHandle>> = Local::new(|| None);

#[cfg(test)]
mod tests;

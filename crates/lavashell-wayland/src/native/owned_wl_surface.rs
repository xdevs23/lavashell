// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use crate::wayland_display::WaylandDisplay;
use lavashell_platform_native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WaylandWindowHandle,
    WindowHandle,
};
use sctk::reexports::client::Proxy;
use sctk::reexports::client::backend::Backend;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use std::ptr::NonNull;

pub(crate) struct OwnedWlSurface {
    surface: WlSurface,
    display: WaylandDisplay,
}

impl OwnedWlSurface {
    pub(crate) fn new(surface: WlSurface, backend: Backend) -> Self {
        Self {
            surface,
            display: WaylandDisplay::new(backend),
        }
    }

    pub(crate) fn wl(&self) -> &WlSurface {
        &self.surface
    }
}

impl HasDisplayHandle for OwnedWlSurface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.display.display_handle()
    }
}

impl HasWindowHandle for OwnedWlSurface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let proxy =
            NonNull::new(self.surface.id().as_ptr().cast()).ok_or(HandleError::Unavailable)?;
        // SAFETY: raw-window-handle has no safe way to make a handle from a pointer. The proxy pointer is non-null, so
        // the `wl_surface` is not destroyed yet. Only dropping this value destroys it, and the handle borrows this
        // value.
        Ok(unsafe { WindowHandle::borrow_raw(WaylandWindowHandle::new(proxy).into()) })
    }
}

// SAFETY: A renderer keeps the raw `wl_surface` and `wl_display` of the handles past their borrow, so the trait is
// unsafe. Only dropping this value destroys the `wl_surface`, and this value stores the display whose backend is
// connected as long as it exists, so both are valid for the whole life of this value.
unsafe impl NativeWindow for OwnedWlSurface {}

impl Drop for OwnedWlSurface {
    fn drop(&mut self) {
        if self.surface.is_alive() {
            self.surface.destroy();
        }
    }
}

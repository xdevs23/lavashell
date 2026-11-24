// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, WaylandDisplayHandle};
use sctk::reexports::client::backend::Backend;
use std::ptr::NonNull;

pub(crate) struct WaylandDisplay(Backend);

impl WaylandDisplay {
    pub(crate) fn new(backend: Backend) -> Self {
        Self(backend)
    }
}

impl HasDisplayHandle for WaylandDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let display = NonNull::new(self.0.display_ptr().cast()).ok_or(HandleError::Unavailable)?;
        // SAFETY: raw-window-handle has no safe way to make a handle from a pointer. The pointer is the non-null
        // `wl_display` of the backend stored in this value, which is connected as long as the backend exists, and the
        // handle borrows this value.
        Ok(unsafe { DisplayHandle::borrow_raw(WaylandDisplayHandle::new(display).into()) })
    }
}

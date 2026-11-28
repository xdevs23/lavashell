// SPDX-License-Identifier: GPL-3.0-only
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// # Safety
/// The display and the surface named by the handles stay valid and connected for the whole life of the value. They
/// stay valid after a handle borrowed from the value is dropped.
pub unsafe trait NativeWindow: HasDisplayHandle + HasWindowHandle + Send + Sync {}

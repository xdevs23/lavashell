// SPDX-License-Identifier: GPL-3.0-only
use crate::RegisteredBackend;
use lavashell_renderer::RendererTarget;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};

/// # Safety
///
/// Implementers ensure that the surface and the display named by the handles they hand out stay valid and connected
/// for the whole life of the value, not only while a handle borrows it.
pub unsafe trait NativeWindow: HasDisplayHandle + HasWindowHandle + Send + Sync {}

pub struct NativeDisplay(Box<dyn HasDisplayHandle + Send + Sync>);

impl NativeDisplay {
    pub fn new(display: impl HasDisplayHandle + Send + Sync + 'static) -> Self {
        Self(Box::new(display))
    }
}

impl HasDisplayHandle for NativeDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}

impl RendererTarget for NativeDisplay {
    type Renderer = RegisteredBackend;
}

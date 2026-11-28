// SPDX-License-Identifier: GPL-3.0-only
use crate::RegisteredBackend;
use lavashell_renderer::RendererTarget;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::sync::Arc;

#[derive(Clone)]
pub struct NativeDisplay(Arc<dyn HasDisplayHandle + Send + Sync>);

impl NativeDisplay {
    pub fn new(display: impl HasDisplayHandle + Send + Sync + 'static) -> Self {
        Self(Arc::new(display))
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

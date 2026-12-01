// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::window::{
    ExportedWindowIdentifier, WindowHandle, WindowRequest, WindowRequestQueue, WindowState,
};

struct ConfiguredWindow {
    requests: WindowRequestQueue,
    state: WindowState,
}

#[derive(Default)]
pub(super) struct SurfaceWindow {
    configured: Option<ConfiguredWindow>,
    exported: Option<ExportedWindowIdentifier>,
}

impl SurfaceWindow {
    pub(super) fn configure(&mut self, state: WindowState) -> WindowHandle {
        let requests = (self.configured.take())
            .map(|configured| configured.requests)
            .unwrap_or_default();
        let configured = self.configured.insert(ConfiguredWindow { requests, state });
        (configured.requests).handle(state, self.exported.clone())
    }

    pub(super) fn export(&mut self, identifier: ExportedWindowIdentifier) -> Option<WindowHandle> {
        self.exported = Some(identifier);
        self.handle()
    }

    pub(super) fn detach(&mut self) {
        *self = Self::default();
    }

    pub(super) fn take_requests(&self) -> Vec<WindowRequest> {
        (self.configured.iter())
            .flat_map(|configured| configured.requests.take())
            .collect()
    }

    fn handle(&self) -> Option<WindowHandle> {
        (self.configured.as_ref())
            .map(|configured| (configured.requests).handle(configured.state, self.exported.clone()))
    }
}

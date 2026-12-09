// SPDX-License-Identifier: GPL-3.0-only
use crate::WebGpuDevice;
use std::sync::Arc;

#[derive(Default)]
pub struct OfferedWebGpuDevice {
    device: Option<Arc<WebGpuDevice>>,
}

impl OfferedWebGpuDevice {
    pub fn offer(&mut self, device: Arc<WebGpuDevice>) {
        self.device = Some(device);
    }

    #[must_use]
    pub fn device(&self) -> Option<&Arc<WebGpuDevice>> {
        self.device.as_ref()
    }
}

impl From<Arc<WebGpuDevice>> for OfferedWebGpuDevice {
    fn from(device: Arc<WebGpuDevice>) -> Self {
        Self {
            device: Some(device),
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::Device;
use std::sync::Arc;

#[derive(Default)]
pub struct OfferedDevice {
    device: Option<Arc<Device>>,
}

impl OfferedDevice {
    pub fn offer(&mut self, device: Arc<Device>) {
        self.device = Some(device);
    }

    #[must_use]
    pub fn device(&self) -> Option<&Arc<Device>> {
        self.device.as_ref()
    }
}

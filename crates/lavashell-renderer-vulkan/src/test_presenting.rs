// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use crate::vulkan::{PresentingBackend, VulkanRenderer};
use lavashell_draw::select_backend;
use lavashell_store::Store;
use lavashell_vulkan::OfferedDevice;
use std::sync::Arc;

pub(crate) fn presenting_backend(
    gpu: &VulkanRenderer,
) -> Result<Box<PresentingBackend>, TestError> {
    let mut registered = Store::default();
    lavashell_draw_vulkan::register::register(&mut registered);
    let mut offered = Store::default();
    offered.layer(|layer: &mut OfferedDevice| layer.offer(Arc::clone(gpu.device())));
    Ok(select_backend::<PresentingBackend>(&registered, &offered)?.value)
}

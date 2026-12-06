// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use crate::vulkan::{HeadlessPresentation, PresentingBackend, VulkanRenderer};
use lavashell_draw::select_backend;
use lavashell_store::Store;
use lavashell_vulkan::OfferedDevice;
use std::sync::Arc;

fn registered_draw_backend() -> Store {
    let mut registered = Store::default();
    lavashell_draw_vulkan::register::register(&mut registered);
    registered
}

pub(crate) fn drawing_renderer(
    presentation: &HeadlessPresentation,
) -> Result<VulkanRenderer, TestError> {
    Ok(VulkanRenderer::new(
        presentation,
        &registered_draw_backend(),
    )?)
}

pub(crate) fn presenting_backend(
    gpu: &VulkanRenderer,
) -> Result<Box<PresentingBackend>, TestError> {
    let mut offered = Store::default();
    offered.layer(|layer: &mut OfferedDevice| layer.offer(Arc::clone(gpu.device())));
    Ok(select_backend::<PresentingBackend>(&registered_draw_backend(), &offered)?.value)
}

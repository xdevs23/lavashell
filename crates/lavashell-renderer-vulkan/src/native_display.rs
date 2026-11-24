// SPDX-License-Identifier: GPL-3.0-only
use crate::wayland_presentation::{WaylandPresentation, WaylandWindow};
use crate::{VulkanBackend, VulkanWindow};
use lavashell_platform::{NativeDisplay, RegisteredBackend};
use lavashell_renderer::{RendererFailure, RendererImplementation};
use std::sync::Arc;

pub(crate) struct NativeDisplayRenderer;

impl RendererImplementation<NativeDisplay> for NativeDisplayRenderer {
    fn renderer_for(&self, display: NativeDisplay) -> Result<RegisteredBackend, RendererFailure> {
        let presentation = WaylandPresentation::new(display).map_err(RendererFailure::of)?;
        Ok(RegisteredBackend::new(
            VulkanBackend::without_streams(presentation),
            |window| -> VulkanWindow { Arc::new(WaylandWindow::new(window)) },
        ))
    }
}

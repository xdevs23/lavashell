// SPDX-License-Identifier: GPL-3.0-only
use crate::wayland_presentation::WaylandPresentation;
use crate::{VulkanBackend, VulkanWindow};
use lavashell_platform::{NativeDisplay, RegisteredBackend};
use lavashell_renderer::{RendererFailure, RendererImplementation};
use lavashell_store::{ProbeOutcome, Store};
use lavashell_vulkan::{Error, WaylandWindow};
use raw_window_handle::HandleError;
use std::sync::Arc;

pub(crate) struct NativeDisplayRenderer;

impl RendererImplementation<NativeDisplay> for NativeDisplayRenderer {
    fn renderer_for(
        &self,
        display: &NativeDisplay,
        registered: &Arc<Store>,
    ) -> ProbeOutcome<RegisteredBackend, RendererFailure> {
        match WaylandPresentation::new(display.clone()) {
            Ok(presentation) => ProbeOutcome::Ready(RegisteredBackend::new(
                VulkanBackend::with_exported_surfaces(presentation, Arc::clone(registered)),
                |window| -> VulkanWindow { Arc::new(WaylandWindow::new(window)) },
            )),
            Err(
                Error::UnsupportedNativeHandle | Error::NativeHandle(HandleError::NotSupported),
            ) => ProbeOutcome::Unavailable,
            Err(error) => ProbeOutcome::Failed(RendererFailure::of(error)),
        }
    }
}

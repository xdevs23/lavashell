// SPDX-License-Identifier: GPL-3.0-only
use crate::wayland_presentation::{WaylandPresentation, WaylandWindow};
use crate::{VulkanBackend, VulkanWindow};
use lavashell_platform::{NativeDisplay, RegisteredBackend};
use lavashell_renderer::{RendererFailure, RendererImplementation};
use lavashell_store::{ProbeOutcome, Store};
use lavashell_vulkan::{DeviceFeatureRequests, Error};
use raw_window_handle::HandleError;
use std::sync::Arc;

pub(crate) struct NativeDisplayRenderer;

impl RendererImplementation<NativeDisplay> for NativeDisplayRenderer {
    fn renderer_for(
        &self,
        display: &NativeDisplay,
        registered: &Store,
    ) -> ProbeOutcome<RegisteredBackend, RendererFailure> {
        let requests = registered.get::<DeviceFeatureRequests>().copied();
        match WaylandPresentation::new(display.clone(), requests.unwrap_or_default()) {
            Ok(presentation) => ProbeOutcome::Ready(RegisteredBackend::new(
                VulkanBackend::without_streams(presentation),
                |window| -> VulkanWindow { Arc::new(WaylandWindow::new(window)) },
            )),
            Err(
                Error::UnsupportedNativeHandle | Error::NativeHandle(HandleError::NotSupported),
            ) => ProbeOutcome::Unavailable,
            Err(error) => ProbeOutcome::Failed(RendererFailure::of(error)),
        }
    }
}

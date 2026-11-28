// SPDX-License-Identifier: GPL-3.0-only
use crate::vulkan::PresentationBackend;
use ash::khr::wayland_surface;
use ash::vk;
use lavashell_platform::NativeDisplay;
use lavashell_vulkan::{
    DeviceFeatureRequests, Error, PhysicalDevice, Presentation, WaylandDisplay,
};
use std::ffi::CStr;

pub(crate) struct WaylandPresentation {
    display: WaylandDisplay<NativeDisplay>,
    feature_requests: DeviceFeatureRequests,
}

impl WaylandPresentation {
    pub(crate) fn new(
        display: NativeDisplay,
        feature_requests: DeviceFeatureRequests,
    ) -> Result<Self, Error> {
        WaylandDisplay::new(display).map(|display| Self {
            display,
            feature_requests,
        })
    }
}

impl PresentationBackend for WaylandPresentation {
    fn surface_extension(&self) -> Option<&'static CStr> {
        Some(wayland_surface::NAME)
    }

    fn feature_requests(&self) -> DeviceFeatureRequests {
        self.feature_requests
    }

    fn supports(&self, physical: &PhysicalDevice<'_>, family: u32) -> Result<Presentation, Error> {
        self.display.presentation(physical, family)
    }

    fn transform(&self) -> Option<vk::SurfaceTransformFlagsKHR> {
        None
    }
}

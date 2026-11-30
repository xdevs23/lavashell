// SPDX-License-Identifier: GPL-3.0-only
use crate::vulkan::PresentationBackend;
use ash::khr::wayland_surface;
use ash::vk;
use lavashell_platform::NativeDisplay;
use lavashell_vulkan::{Error, PhysicalDevice, Presentation, WaylandDisplay};
use std::ffi::CStr;

pub(crate) struct WaylandPresentation {
    display: WaylandDisplay<NativeDisplay>,
}

impl WaylandPresentation {
    pub(crate) fn new(display: NativeDisplay) -> Result<Self, Error> {
        WaylandDisplay::new(display).map(|display| Self { display })
    }
}

impl PresentationBackend for WaylandPresentation {
    fn surface_extension(&self) -> Option<&'static CStr> {
        Some(wayland_surface::NAME)
    }

    fn supports(&self, physical: &PhysicalDevice<'_>, family: u32) -> Result<Presentation, Error> {
        self.display.presentation(physical, family)
    }

    fn transform(&self) -> Option<vk::SurfaceTransformFlagsKHR> {
        None
    }
}

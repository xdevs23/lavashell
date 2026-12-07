// SPDX-License-Identifier: GPL-3.0-only
use crate::vulkan::{
    FOREIGN_IMPORT_EXTENSIONS, ForeignBuffer, HeadlessPresentation, PresentationBackend,
};
use ash::vk;
use lavashell_draw::{ColorPrimaries, ExternalAlpha, ExternalColor, SampledTransfer};
use lavashell_test_vulkan::ProducedForeignMemory;
use lavashell_vulkan::{ForeignMemory, PhysicalDevice, Presentation};
use std::ffi::CStr;

pub(crate) const IMPORTED_COLOR: ExternalColor = ExternalColor {
    primaries: ColorPrimaries::Srgb,
    transfer: SampledTransfer::Srgb,
    alpha: ExternalAlpha::Premultiplied,
};

pub(crate) struct ForeignPresentation(pub HeadlessPresentation);

impl PresentationBackend for ForeignPresentation {
    fn surface_extension(&self) -> Option<&'static CStr> {
        self.0.surface_extension()
    }

    fn additional_device_extensions(&self) -> Vec<&'static CStr> {
        let mut extensions = FOREIGN_IMPORT_EXTENSIONS.to_vec();
        for name in ProducedForeignMemory::EXTENSIONS {
            if !extensions.contains(name) {
                extensions.push(name);
            }
        }
        extensions
    }

    fn supports(
        &self,
        physical: &PhysicalDevice<'_>,
        family: u32,
    ) -> Result<Presentation, lavashell_vulkan::Error> {
        self.0.supports(physical, family)
    }

    fn transform(&self) -> Option<vk::SurfaceTransformFlagsKHR> {
        self.0.transform()
    }
}

impl ForeignBuffer for ProducedForeignMemory {
    fn alpha(&self) -> ExternalAlpha {
        IMPORTED_COLOR.alpha
    }
}

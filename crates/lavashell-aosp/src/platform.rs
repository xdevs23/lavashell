// SPDX-License-Identifier: GPL-3.0-only

use crate::buffer_importer::ReleaseFences;
pub(crate) use crate::hardware_buffer::{HardwareBufferMemory, PropertiesError};
pub(crate) use crate::presentation::{AospBackend, vulkan_window};
pub(crate) use ::ndk;
pub(crate) use lavashell_renderer::Sampling;
pub(crate) use lavashell_renderer_vulkan::Error as ReleaseError;
pub(crate) use lavashell_renderer_vulkan::{
    Completion, ForeignImport, ForeignImporter, SampledMemory, VulkanRenderer,
};
use std::os::fd::OwnedFd;

impl ReleaseFences for ForeignImporter {
    fn copy_release_fence(&self, fence: &OwnedFd) -> std::io::Result<OwnedFd> {
        fence.try_clone()
    }
}

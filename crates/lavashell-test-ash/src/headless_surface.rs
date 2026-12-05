// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;

/// # Safety
/// The instance enabled `VK_EXT_headless_surface` and is live. The caller destroys the returned surface before the
/// instance.
pub unsafe fn create_headless_surface(
    entry: &ash::Entry,
    instance: &ash::Instance,
) -> Result<vk::SurfaceKHR, vk::Result> {
    let functions = ash::ext::headless_surface::Instance::new(entry, instance);
    let info = vk::HeadlessSurfaceCreateInfoEXT::default();
    // SAFETY: ash 0.38 offers vkCreateHeadlessSurfaceEXT only as an unsafe function. The caller guarantees that the
    // instance is live and enabled the extension, and `info` exists through the call.
    unsafe { functions.create_headless_surface(&info, None) }
}

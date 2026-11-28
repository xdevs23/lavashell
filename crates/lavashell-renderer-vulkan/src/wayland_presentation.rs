// SPDX-License-Identifier: GPL-3.0-only
use crate::vulkan::{PresentationBackend, Window};
use ash::khr::wayland_surface;
use ash::vk;
use lavashell_platform::{NativeDisplay, NativeWindow};
use lavashell_vulkan::{
    DeviceFeatureRequests, Error, ExtensionSet, Instance, PhysicalDevice, Presentation,
};
use raw_window_handle::{HandleError, HasDisplayHandle, RawDisplayHandle, RawWindowHandle};
use std::ffi::{CStr, c_void};
use std::ptr::NonNull;
use std::sync::Arc;

pub(crate) struct WaylandPresentation {
    display: NativeDisplay,
    feature_requests: DeviceFeatureRequests,
}

impl WaylandPresentation {
    pub(crate) fn new(
        display: NativeDisplay,
        feature_requests: DeviceFeatureRequests,
    ) -> Result<Self, Error> {
        wayland_display(&display).map(|_display_read_again_by_each_query| Self {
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
        let functions = wayland_functions(physical.instance())?;
        let query = functions
            .fp()
            .get_physical_device_wayland_presentation_support_khr;
        let display = wayland_display(&self.display)?;
        // SAFETY: ash 0.38 has no safe form of vkGetPhysicalDeviceWaylandPresentationSupportKHR. The ash wrapper also
        // requires a `&mut wl_display`, which cannot be made from a display shared with libwayland, so this code calls
        // the function pointer with the raw pointer. The physical device belongs to the live instance, which has
        // Wayland surfaces enabled. The pointer is the `wl_display` handed out by the display stored in this value,
        // which is connected as long as it exists.
        let supported = unsafe { query(physical.handle(), family, display.as_ptr().cast()) };
        Ok(if supported == vk::TRUE {
            Presentation::Supported
        } else {
            Presentation::Unsupported
        })
    }

    fn transform(&self) -> Option<vk::SurfaceTransformFlagsKHR> {
        None
    }
}

pub(crate) struct WaylandWindow(Arc<dyn NativeWindow>);

impl WaylandWindow {
    pub(crate) fn new(window: Arc<dyn NativeWindow>) -> Self {
        Self(window)
    }
}

// SAFETY: A `Surface` destroys the handle that `create_surface` returns and cannot check it, so the trait is unsafe.
// `create_surface` creates a new surface for `instance` from the `wl_surface` that the native window hands out, and
// only the `Surface` that gets the surface from `create_surface` destroys it. This value has an `Arc` to the native
// window, and the contract of `NativeWindow` requires the `wl_surface` and the `wl_display` to be valid for the whole
// life of the window, so both exist as long as this value does.
unsafe impl Window for WaylandWindow {
    fn create_surface(&self, instance: &Instance) -> Result<vk::SurfaceKHR, Error> {
        let functions = wayland_functions(instance)?;
        let display = wayland_display(&*self.0)?;
        let surface = match self.0.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Wayland(handle)) => handle.surface,
            Ok(_) => return Err(Error::UnsupportedNativeHandle),
            Err(HandleError::Unavailable) => return Err(Error::DestroyedWindow),
            Err(error) => return Err(Error::NativeHandle(error)),
        };
        let info = vk::WaylandSurfaceCreateInfoKHR::default()
            .display(display.as_ptr().cast())
            .surface(surface.as_ptr().cast());
        // SAFETY: ash 0.38 has no safe form of vkCreateWaylandSurfaceKHR, and the maintained crates cannot make a
        // surface from a `wl_surface` safely. The instance has the extension enabled, as `wayland_functions` checked.
        // Both pointers come from handles that the native window hands out, and the contract of `NativeWindow` requires
        // both to be valid for the whole life of the window. The `Surface` contains an `Arc` to this value, so both
        // outlive the Vulkan surface.
        unsafe { functions.create_wayland_surface(&info, None) }.map_err(Error::CreateSurface)
    }
}

fn wayland_display(display: &(impl HasDisplayHandle + ?Sized)) -> Result<NonNull<c_void>, Error> {
    match display.display_handle().map(|handle| handle.as_raw()) {
        Ok(RawDisplayHandle::Wayland(handle)) => Ok(handle.display),
        Ok(_) => Err(Error::UnsupportedNativeHandle),
        Err(error) => Err(Error::NativeHandle(error)),
    }
}

fn wayland_functions(instance: &Instance) -> Result<wayland_surface::Instance, Error> {
    instance.require(&[wayland_surface::NAME])?;
    Ok(wayland_surface::Instance::new(
        instance.entry(),
        instance.ash(),
    ))
}

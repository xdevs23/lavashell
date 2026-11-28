// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, ExtensionSet, Instance, PhysicalDevice, Presentation, Window};
use ash::khr::wayland_surface;
use ash::vk;
use lavashell_platform_native_window::NativeWindow;
use raw_window_handle::{
    HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

pub struct WaylandDisplay<D>(D);

impl<D: HasDisplayHandle> WaylandDisplay<D> {
    pub fn new(display: D) -> Result<Self, Error> {
        wayland_display(&display).map(|_display_read_again_by_each_query| Self(display))
    }

    pub fn presentation(
        &self,
        physical: &PhysicalDevice<'_>,
        family: u32,
    ) -> Result<Presentation, Error> {
        let functions = wayland_functions(physical.instance())?;
        let query = functions
            .fp()
            .get_physical_device_wayland_presentation_support_khr;
        let display = wayland_display(&self.0)?;
        // SAFETY: The physical device belongs to the live instance, which has Wayland surfaces enabled, as
        // `wayland_functions` checked. The pointer is the display handle's `wl_display`, which stays connected while
        // `self` is borrowed. ash 0.38 offers vkGetPhysicalDeviceWaylandPresentationSupportKHR only as an unsafe
        // function. Its wrapper requires a `&mut wl_display`, which cannot be made from a display shared with
        // libwayland, so this code calls the function pointer with the raw pointer.
        let supported = unsafe { query(physical.handle(), family, display.as_ptr().cast()) };
        Ok(if supported == vk::TRUE {
            Presentation::Supported
        } else {
            Presentation::Unsupported
        })
    }
}

pub struct WaylandWindow(Arc<dyn NativeWindow>);

impl WaylandWindow {
    #[must_use]
    pub fn new(window: Arc<dyn NativeWindow>) -> Self {
        Self(window)
    }
}

// SAFETY: `create_surface` creates a new surface for `instance` from the window handles. Only the `Surface` that receives
// the surface destroys it. The `Surface` holds an `Arc` to this value, and this value holds an `Arc` to the window.
// `NativeWindow` requires the display and the surface to stay valid for the window's whole life. A `Surface` destroys
// the handle that `create_surface` returns and cannot check it, so the trait is unsafe.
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
        // SAFETY: The instance has the extension enabled, as `wayland_functions` checked. Both pointers come from the
        // window handles. `NativeWindow` requires them to stay valid while the window lives. The `Surface` that
        // receives the surface holds the window through this value. `info` lives through the call. ash 0.38 offers
        // vkCreateWaylandSurfaceKHR only as an unsafe function.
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

// SPDX-License-Identifier: GPL-3.0-only
use crate::ownership::{KeepAlive, Ownership};
use crate::{Error, ExtensionSet, Extensions, PhysicalDevice};
use ash::vk;
use std::ffi::CStr;
use std::sync::Arc;

pub struct InstanceRequest<'a> {
    pub api_version: u32,
    pub extensions: &'a [&'static CStr],
}

pub struct HostInstance {
    pub entry: ash::Entry,
    pub handle: ash::Instance,
    pub api_version: u32,
    pub extensions: Vec<&'static CStr>,
}

pub struct Instance {
    handle: Ownership<ash::Instance>,
    entry: ash::Entry,
    api_version: u32,
    extensions: Vec<&'static CStr>,
}

impl Instance {
    pub fn available_extensions() -> Result<Extensions, Error> {
        let entry = ash::Entry::linked();
        // SAFETY: ash 0.38 offers vkEnumerateInstanceExtensionProperties only as an unsafe function. The linked entry
        // is loaded for the whole program, and no layer name is passed, so no pointer has to outlive the call.
        let properties = unsafe { entry.enumerate_instance_extension_properties(None) };
        properties
            .map(Extensions::new)
            .map_err(Error::InstanceExtensions)
    }

    pub fn create(request: &InstanceRequest) -> Result<Arc<Self>, Error> {
        Self::available_extensions()?.require(request.extensions)?;
        let entry = ash::Entry::linked();
        let names = request
            .extensions
            .iter()
            .map(|name| name.as_ptr())
            .collect::<Vec<_>>();
        let application = vk::ApplicationInfo::default().api_version(request.api_version);
        let info = vk::InstanceCreateInfo::default()
            .application_info(&application)
            .enabled_extension_names(&names);
        // SAFETY: ash 0.38 offers vkCreateInstance only as an unsafe function. `info`, the application info and the
        // names pointed to by `info` exist through the call. `require` above found every name among the offered
        // extensions.
        let instance =
            unsafe { entry.create_instance(&info, None) }.map_err(Error::CreateInstance)?;
        Ok(Arc::new(Self {
            handle: Ownership::Owned(instance),
            entry,
            api_version: request.api_version,
            extensions: request.extensions.to_vec(),
        }))
    }

    pub(crate) fn borrowed(host: HostInstance, keep_alive: KeepAlive) -> Self {
        Self {
            handle: Ownership::Borrowed {
                handle: host.handle,
                _keep_alive: keep_alive,
            },
            entry: host.entry,
            api_version: host.api_version,
            extensions: host.extensions,
        }
    }

    pub fn physical_devices(self: &Arc<Self>) -> Result<Vec<PhysicalDevice<'_>>, Error> {
        // SAFETY: ash 0.38 offers vkEnumeratePhysicalDevices only as an unsafe function. Its one condition, a live
        // instance, is met while `self` is borrowed.
        let handles = unsafe { self.ash().enumerate_physical_devices() };
        let handles = handles.map_err(Error::PhysicalDevices)?;
        Ok(handles
            .into_iter()
            .map(|handle| PhysicalDevice::new(self, handle))
            .collect())
    }

    pub fn physical_device_with_driver(
        self: &Arc<Self>,
        wanted: vk::DriverId,
    ) -> Result<PhysicalDevice<'_>, Error> {
        let devices = self.physical_devices()?;
        let found = (devices.iter())
            .map(PhysicalDevice::driver_id)
            .collect::<Result<Vec<_>, _>>()?;
        (devices.into_iter().zip(&found))
            .find_map(|(device, driver)| (*driver == wanted).then_some(device))
            .ok_or(Error::MissingDriver { wanted, found })
    }

    #[must_use]
    pub fn ash(&self) -> &ash::Instance {
        self.handle.handle()
    }

    #[must_use]
    pub fn entry(&self) -> &ash::Entry {
        &self.entry
    }

    #[must_use]
    pub fn api_version(&self) -> u32 {
        self.api_version
    }

    #[must_use]
    pub fn extensions(&self) -> &[&'static CStr] {
        &self.extensions
    }
}

impl ExtensionSet for Instance {
    fn contains(&self, name: &CStr) -> bool {
        self.extensions.contains(&name)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Ownership::Owned(handle) = &self.handle {
            // SAFETY: ash 0.38 offers vkDestroyInstance only as an unsafe function. The instance was created here.
            // Every device and surface made from the instance has an `Arc` of the instance, so none of them is left
            // when it drops.
            unsafe { handle.destroy_instance(None) };
        }
    }
}

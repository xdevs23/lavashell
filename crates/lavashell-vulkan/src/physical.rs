// SPDX-License-Identifier: GPL-3.0-only
use crate::{ColorFormat, DeviceIdentity, Error, ExtensionSet, Extensions, Instance};
use ash::vk;
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::flag_set;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct PhysicalDevice<'i> {
    instance: &'i Arc<Instance>,
    handle: vk::PhysicalDevice,
}

flag_set!(
    pub enum DeviceFeature in Features {
        SamplerYcbcrConversion,
        SwapchainMaintenance,
        DualSourceBlending,
        RobustBufferAccess,
    }
    pub(crate) const ALL;
);

impl DeviceFeature {
    pub(crate) fn missing(self) -> Error {
        match self {
            Self::SamplerYcbcrConversion => Error::MissingYcbcrConversion,
            Self::SwapchainMaintenance => Error::MissingSwapchainMaintenance,
            Self::DualSourceBlending => Error::MissingDualSrcBlend,
            Self::RobustBufferAccess => Error::MissingRobustBufferAccess,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ExtendedFeatures {
    sampler_ycbcr_conversion: vk::Bool32,
    swapchain_maintenance: vk::Bool32,
}

#[derive(Clone)]
pub struct MemoryBudgetSupport {
    instance: Arc<Instance>,
    device: vk::PhysicalDevice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrmRenderNode {
    pub major: u32,
    pub minor: u32,
}

impl DrmRenderNode {
    #[must_use]
    pub fn linux_device_id(self) -> u64 {
        rustix::fs::makedev(self.major, self.minor)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HeapBudget {
    pub heap: vk::MemoryHeap,
    pub budget: vk::DeviceSize,
    pub usage: vk::DeviceSize,
}

impl<'i> PhysicalDevice<'i> {
    pub(crate) fn new(instance: &'i Arc<Instance>, handle: vk::PhysicalDevice) -> Self {
        Self { instance, handle }
    }

    #[must_use]
    pub fn handle(&self) -> vk::PhysicalDevice {
        self.handle
    }

    #[must_use]
    pub fn instance(&self) -> &'i Arc<Instance> {
        self.instance
    }

    pub(crate) fn optimal_tiling_features(&self, format: vk::Format) -> vk::FormatFeatureFlags {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceFormatProperties only as an unsafe function. The handle belongs to
        // the instance, which exists while it is borrowed.
        let properties = unsafe {
            (self.instance.ash()).get_physical_device_format_properties(self.handle, format)
        };
        properties.optimal_tiling_features
    }

    #[must_use]
    pub fn renders_into(&self, format: ColorFormat) -> bool {
        (self.optimal_tiling_features(format.format()))
            .contains(vk::FormatFeatureFlags::COLOR_ATTACHMENT)
    }

    pub fn properties(&self) -> vk::PhysicalDeviceProperties {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceProperties only as an unsafe function. The handle belongs to the
        // instance, which is live while it is borrowed.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_properties(self.handle)
        }
    }

    pub fn name(&self) -> Result<String, Error> {
        let properties = self.properties();
        let name = properties
            .device_name_as_c_str()
            .map_err(Error::DeviceName)?;
        let name = name.to_str().map_err(Error::DeviceNameEncoding)?;
        Ok(name.to_owned())
    }

    pub fn identity(&self) -> Result<DeviceIdentity, Error> {
        let mut id = vk::PhysicalDeviceIDProperties::default();
        self.read_properties(&mut vk::PhysicalDeviceProperties2::default().push_next(&mut id))?;
        Ok(DeviceIdentity {
            device_uuid: id.device_uuid,
            driver_uuid: id.driver_uuid,
        })
    }

    pub fn device_uuid(&self) -> Result<[u8; vk::UUID_SIZE], Error> {
        self.identity().map(|identity| identity.device_uuid)
    }

    #[must_use]
    pub fn pipeline_cache_uuid(&self) -> [u8; vk::UUID_SIZE] {
        self.properties().pipeline_cache_uuid
    }

    pub fn driver_id(&self) -> Result<vk::DriverId, Error> {
        self.require_version(vk::API_VERSION_1_2)?;
        let mut driver = vk::PhysicalDeviceDriverProperties::default();
        self.read_properties(&mut vk::PhysicalDeviceProperties2::default().push_next(&mut driver))?;
        Ok(driver.driver_id)
    }

    pub fn drm_render_node(&self) -> Result<Option<DrmRenderNode>, Error> {
        if self.version() < vk::API_VERSION_1_1
            || !self
                .extensions()?
                .contains(ash::ext::physical_device_drm::NAME)
        {
            return Ok(None);
        }
        let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
        self.read_properties(&mut vk::PhysicalDeviceProperties2::default().push_next(&mut drm))?;
        if drm.has_render != vk::TRUE {
            return Ok(None);
        }
        let (Ok(major), Ok(minor)) = (
            u32::try_from(drm.render_major),
            u32::try_from(drm.render_minor),
        ) else {
            return Ok(None);
        };
        Ok(Some(DrmRenderNode { major, minor }))
    }

    fn read_properties(&self, properties: &mut vk::PhysicalDeviceProperties2) -> Result<(), Error> {
        self.require_version(vk::API_VERSION_1_1)?;
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceProperties2 only as an unsafe function. The handle belongs to the
        // borrowed, live instance. The version check above confirmed Vulkan 1.1, which the call needs. The callers
        // chain only structures of the Vulkan versions that they checked.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_properties2(self.handle, properties);
        }
        Ok(())
    }

    #[must_use]
    pub fn features(&self) -> Features {
        let core = self.core_features();
        let extended = self.extended_features();
        let offered = |feature: &DeviceFeature| match feature {
            DeviceFeature::SamplerYcbcrConversion => extended.sampler_ycbcr_conversion,
            DeviceFeature::SwapchainMaintenance => extended.swapchain_maintenance,
            DeviceFeature::DualSourceBlending => core.dual_src_blend,
            DeviceFeature::RobustBufferAccess => core.robust_buffer_access,
        } == vk::TRUE;
        Features::new(DeviceFeature::ALL.into_iter().filter(offered))
    }

    fn core_features(&self) -> vk::PhysicalDeviceFeatures {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceFeatures only as an unsafe function. The handle belongs to the
        // borrowed, live instance, and Vulkan 1.0 defines the call.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_features(self.handle)
        }
    }

    fn extended_features(&self) -> ExtendedFeatures {
        if self.version() < vk::API_VERSION_1_1 {
            return ExtendedFeatures::default();
        }
        let mut ycbcr = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
        let mut maintenance = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
        let mut features = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut ycbcr)
            .push_next(&mut maintenance);
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceFeatures2 only as an unsafe function. The handle belongs to the
        // borrowed, live instance. The version check above confirmed Vulkan 1.1, which the call and its chain need. A
        // driver that does not offer the swapchain maintenance extension leaves its structure untouched, which reads as
        // false.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_features2(self.handle, &mut features);
        }
        ExtendedFeatures {
            sampler_ycbcr_conversion: ycbcr.sampler_ycbcr_conversion,
            swapchain_maintenance: maintenance.swapchain_maintenance1,
        }
    }

    pub fn extensions(&self) -> Result<Extensions, Error> {
        // SAFETY: ash 0.38 offers vkEnumerateDeviceExtensionProperties only as an unsafe function. The handle belongs
        // to the borrowed, live instance, and no layer name is passed.
        let properties = unsafe {
            self.instance
                .ash()
                .enumerate_device_extension_properties(self.handle)
        };
        properties
            .map(Extensions::new)
            .map_err(Error::DeviceExtensions)
    }

    #[must_use]
    pub fn queue_families(&self) -> Vec<vk::QueueFamilyProperties> {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceQueueFamilyProperties only as an unsafe function. The handle
        // belongs to the instance, which is live while it is borrowed.
        unsafe { (self.instance.ash()).get_physical_device_queue_family_properties(self.handle) }
    }

    pub fn memory_properties(&self) -> vk::PhysicalDeviceMemoryProperties {
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceMemoryProperties only as an unsafe function. The handle belongs to
        // the instance, which is live while it is borrowed.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_memory_properties(self.handle)
        }
    }

    pub fn memory_budget(&self) -> Result<Option<Vec<HeapBudget>>, Error> {
        (self.memory_budget_support()?)
            .map(|support| self.memory_budget_with(&support))
            .transpose()
    }

    pub fn memory_budget_support(&self) -> Result<Option<MemoryBudgetSupport>, Error> {
        let supported = self.version() >= vk::API_VERSION_1_1
            && self.extensions()?.contains(ash::ext::memory_budget::NAME);
        Ok(supported.then(|| MemoryBudgetSupport {
            instance: Arc::clone(self.instance),
            device: self.handle,
        }))
    }

    pub fn memory_budget_with(
        &self,
        support: &MemoryBudgetSupport,
    ) -> Result<Vec<HeapBudget>, Error> {
        if !Arc::ptr_eq(&support.instance, self.instance) || support.device != self.handle {
            return Err(Error::ForeignObject);
        }
        let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let mut properties = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
        // SAFETY: ash 0.38 offers vkGetPhysicalDeviceMemoryProperties2 only as an unsafe function. The handle belongs
        // to the borrowed, live instance. A `MemoryBudgetSupport` exists only after `memory_budget_support` confirmed
        // for its device Vulkan 1.1, which the call needs, and `VK_EXT_memory_budget`, which defines the structure in
        // the chain. The support holds its instance alive, so no other device of any instance takes over its handle.
        // The check above that `support.device == self.handle` on the same instance ensures that this physical device
        // itself passed both checks. The chain exists through the call.
        unsafe {
            self.instance
                .ash()
                .get_physical_device_memory_properties2(self.handle, &mut properties);
        }
        let memory = properties.memory_properties;
        let heaps = (memory.memory_heaps_as_slice().iter())
            .zip(budget.heap_budget.into_iter().zip(budget.heap_usage))
            .map(|(heap, (budget, usage))| HeapBudget {
                heap: *heap,
                budget,
                usage,
            });
        Ok(heaps.collect())
    }

    pub(crate) fn require_version(&self, required: u32) -> Result<(), Error> {
        let available = self.version();
        if available < required {
            return Err(Error::ApiVersion {
                required,
                available,
            });
        }
        Ok(())
    }

    fn version(&self) -> u32 {
        self.instance
            .api_version()
            .min(self.properties().api_version)
    }
}

#[cfg(test)]
mod tests;

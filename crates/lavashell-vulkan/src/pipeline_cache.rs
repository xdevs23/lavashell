// SPDX-License-Identifier: GPL-3.0-only
use crate::{Device, Error};
use ash::vk;
use lavashell_actor::lock_ignoring_poison;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub struct PipelineCache {
    device: Arc<Device>,
    handle: vk::PipelineCache,
    pipelines_built: AtomicU64,
}

#[derive(Default)]
pub struct OfferedPipelineCache {
    initial: Option<Vec<u8>>,
    cache: Mutex<Option<Arc<PipelineCache>>>,
}

impl PipelineCache {
    pub fn new(device: &Arc<Device>, initial: Option<&[u8]>) -> Result<Arc<Self>, Error> {
        let properties = device.physical_device().properties();
        let matching = initial.filter(|bytes| written_for(bytes, &properties));
        let info =
            vk::PipelineCacheCreateInfo::default().initial_data(matching.unwrap_or_default());
        // SAFETY: ash 0.38 offers vkCreatePipelineCache only as an unsafe function. The device exists as long as its
        // `Arc`. The initial bytes are passed only when their header names the vendor, the device and the
        // pipeline-cache UUID of this device, the header that drivers check before they read the rest. The bytes exist
        // through the call.
        let handle = unsafe { device.ash().create_pipeline_cache(&info, None) }
            .map_err(Error::CreatePipelineCache)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            pipelines_built: AtomicU64::new(0),
        }))
    }

    pub fn bytes(&self) -> Result<Vec<u8>, Error> {
        // SAFETY: ash 0.38 offers vkGetPipelineCacheData only as an unsafe function. The cache belongs to the live
        // device, and the driver synchronizes reads of a cache with pipelines created from it.
        unsafe { self.device.ash().get_pipeline_cache_data(self.handle) }
            .map_err(Error::PipelineCacheData)
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }

    #[must_use]
    pub fn pipelines_built(&self) -> u64 {
        self.pipelines_built.load(Ordering::Relaxed)
    }

    pub(crate) fn handle(&self) -> vk::PipelineCache {
        self.handle
    }

    pub(crate) fn count_built_pipeline(&self) {
        let _count_before = self.pipelines_built.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for PipelineCache {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyPipelineCache only as an unsafe function. The cache belongs to the live
        // device. Pipeline creation borrows the cache, so no creation that uses it runs when it drops.
        unsafe { self.device.ash().destroy_pipeline_cache(self.handle, None) };
    }
}

impl OfferedPipelineCache {
    pub fn offer(&mut self, bytes: Vec<u8>) {
        self.initial = Some(bytes);
    }

    pub fn cache(&self, device: &Arc<Device>) -> Result<Arc<PipelineCache>, Error> {
        let mut current = lock_ignoring_poison(&self.cache);
        if let Some(cache) = current.as_ref()
            && Arc::ptr_eq(cache.device(), device)
        {
            return Ok(Arc::clone(cache));
        }
        let created = PipelineCache::new(device, self.initial.as_deref())?;
        *current = Some(Arc::clone(&created));
        Ok(created)
    }

    pub fn bytes(&self) -> Result<Option<Vec<u8>>, Error> {
        let current = lock_ignoring_poison(&self.cache).clone();
        current.map(|cache| cache.bytes()).transpose()
    }
}

// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#pipelines-cache-header
pub(crate) fn written_for(bytes: &[u8], properties: &vk::PhysicalDeviceProperties) -> bool {
    let word = |at: usize| {
        let word = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_ne_bytes(word))
    };
    let header_version = u32::try_from(vk::PipelineCacheHeaderVersion::ONE.as_raw()).ok();
    let header_bytes = u32::try_from(size_of::<vk::PipelineCacheHeaderVersionOne>()).ok();
    (word(0).zip(header_bytes)).is_some_and(|(length, needed)| length >= needed)
        && word(4) == header_version
        && word(8) == Some(properties.vendor_id)
        && word(12) == Some(properties.device_id)
        && bytes.get(16..16 + vk::UUID_SIZE) == Some(properties.pipeline_cache_uuid.as_slice())
}

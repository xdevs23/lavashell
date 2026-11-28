// SPDX-License-Identifier: GPL-3.0-only
use crate::error::BackendStep;
use crate::{BACKEND_NAME, VulkanDrawBackend, VulkanDrawError};
use lavashell_draw::{CanvasBackend, DrawError, HostTarget, register_backend};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use lavashell_vulkan::{
    DeviceFeatureRequests, OfferedDevice, OfferedPipelineCache, PipelineCache, RenderTarget,
    RequestableFeature,
};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    store.layer::<DeviceFeatureRequests>(|requests| {
        requests.request(RequestableFeature::DualSourceBlending);
    });
    register_backend::<HostTarget>(
        store,
        BACKEND_NAME,
        ContenderRank::Preferred,
        Arc::new(probe),
    );
    register_backend::<RenderTarget>(
        store,
        BACKEND_NAME,
        ContenderRank::Preferred,
        Arc::new(probe),
    );
}

fn backend_for(offered: &Store) -> Option<Result<VulkanDrawBackend, VulkanDrawError>> {
    let device = offered
        .get::<OfferedDevice>()
        .and_then(OfferedDevice::device)?;
    let cache = match offered.get::<OfferedPipelineCache>() {
        Some(offered_cache) => offered_cache.cache(device),
        None => PipelineCache::new(device, None),
    };
    Some(
        cache
            .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
            .and_then(|cache| VulkanDrawBackend::new(&cache)),
    )
}

fn probe<Target>(offered: &Store) -> ProbeOutcome<Box<dyn CanvasBackend<Target>>, DrawError>
where
    VulkanDrawBackend: CanvasBackend<Target>,
{
    match backend_for(offered) {
        None => ProbeOutcome::Unavailable,
        Some(Ok(backend)) => ProbeOutcome::Ready(Box::new(backend)),
        Some(Err(failure)) => ProbeOutcome::Failed(failure.into()),
    }
}

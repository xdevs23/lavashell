// SPDX-License-Identifier: GPL-3.0-only
use crate::error::BackendStep;
use crate::shader_calibration::CalibrationKey;
use crate::shader_routing::CalibrationStore;
use crate::{BACKEND_NAME, VulkanDrawBackend, VulkanDrawError};
use ash::vk;
use lavashell_draw::{DrawError, ProgramLayer, SurfaceBackend, register_backend};
use lavashell_enum_values::FlagSet;
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use lavashell_vulkan::{
    Device, DeviceFeature, DeviceFeatureRequests, OfferedDevice, OfferedPipelineCache,
    OfferedShaderCalibration, PipelineCache, RenderTarget, RequestableFeature,
};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    store.layer::<DeviceFeatureRequests>(|requests| {
        requests.request(RequestableFeature::DualSourceBlending);
        requests.request(RequestableFeature::RobustBufferAccess);
    });
    register_backend::<PresentingBackend>(
        store,
        BACKEND_NAME,
        ContenderRank::Preferred,
        Arc::new(|registered, offered| {
            probe(registered, offered, |backend| -> Box<PresentingBackend> {
                Box::new(backend)
            })
        }),
    );
}

type PresentingBackend = dyn SurfaceBackend<RenderTarget, vk::SurfaceFormatKHR>;

fn backend_for(
    registered: &Store,
    offered: &Store,
) -> Option<Result<VulkanDrawBackend, DrawError>> {
    let device = offered
        .get::<OfferedDevice>()
        .and_then(OfferedDevice::device)?;
    Some(start_backend(registered, offered, device).map_err(DrawError::from))
}

fn start_backend(
    registered: &Store,
    offered: &Store,
    device: &Arc<Device>,
) -> Result<VulkanDrawBackend, VulkanDrawError> {
    let robust = DeviceFeature::RobustBufferAccess;
    if !device.features().contains(robust) {
        return Err(VulkanDrawError::at(BackendStep::CreatePipelines)(
            lavashell_vulkan::Error::FeatureNotEnabled(robust),
        ));
    }
    let programs =
        ProgramLayer::registered_in(registered).map_err(VulkanDrawError::ReadPrograms)?;
    let cache = match offered.get::<OfferedPipelineCache>() {
        Some(offered_cache) => offered_cache.cache(device),
        None => PipelineCache::new(device, None),
    };
    let cache = cache.map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
    match offered.get::<OfferedShaderCalibration>() {
        Some(calibration) => {
            let key = CalibrationKey::of(&device.physical_device().properties());
            let store = CalibrationStore::new(key, calibration.measured().clone());
            VulkanDrawBackend::calibrating_shader_groups(
                &cache,
                &programs,
                store,
                calibration.stored(),
                calibration.probes(),
            )
        }
        None => VulkanDrawBackend::new(&cache, &programs),
    }
}

fn probe<Backend: ?Sized>(
    registered: &Store,
    offered: &Store,
    boxed: impl FnOnce(VulkanDrawBackend) -> Box<Backend>,
) -> ProbeOutcome<Box<Backend>, DrawError> {
    match backend_for(registered, offered) {
        None => ProbeOutcome::Unavailable,
        Some(Ok(backend)) => ProbeOutcome::Ready(boxed(backend)),
        Some(Err(failure)) => ProbeOutcome::Failed(failure),
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    BACKEND_NAME, OfferedWebGpuPipelines, WebGpuDrawBackend, WebGpuDrawError, WebGpuPipelines,
    WebGpuRenderTarget,
};
use lavashell_draw::{DrawError, ProgramLayer, SurfaceBackend, register_backend};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use lavashell_webgpu::{CanvasFormat, OfferedWebGpuDevice, WebGpuDevice};
use std::sync::Arc;

type CanvasDrawing = dyn SurfaceBackend<WebGpuRenderTarget, CanvasFormat>;

pub fn register(store: &mut Store) {
    register_backend::<CanvasDrawing>(
        store,
        BACKEND_NAME,
        ContenderRank::Preferred,
        Arc::new(|_, offered| probe(offered)),
    );
}

pub async fn compile_registered_pipelines(
    registered: &Store,
    device: &Arc<WebGpuDevice>,
) -> Result<WebGpuPipelines, DrawError> {
    let programs =
        ProgramLayer::registered_in(registered).map_err(WebGpuDrawError::ReadPrograms)?;
    WebGpuPipelines::compile(device, &programs).await
}

fn probe(offered: &Store) -> ProbeOutcome<Box<CanvasDrawing>, DrawError> {
    let Some(device) = (offered.get::<OfferedWebGpuDevice>()).and_then(OfferedWebGpuDevice::device)
    else {
        return ProbeOutcome::Unavailable;
    };
    match start_backend(offered, device) {
        Ok(backend) => ProbeOutcome::Ready(Box::new(backend)),
        Err(failure) => ProbeOutcome::Failed(DrawError::from(failure)),
    }
}

fn start_backend(
    offered: &Store,
    device: &Arc<WebGpuDevice>,
) -> Result<WebGpuDrawBackend, WebGpuDrawError> {
    let pipelines = (offered.get::<OfferedWebGpuPipelines>())
        .and_then(OfferedWebGpuPipelines::pipelines)
        .ok_or(WebGpuDrawError::PipelinesNotOffered)?;
    if !Arc::ptr_eq(pipelines.device(), device) {
        return Err(WebGpuDrawError::ForeignPipelines);
    }
    WebGpuDrawBackend::new(Arc::clone(pipelines))
}

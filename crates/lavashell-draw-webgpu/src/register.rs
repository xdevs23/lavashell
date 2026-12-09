// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    BACKEND_NAME, OfferedWebGpuPipelines, WebGpuDrawBackend, WebGpuDrawError, WebGpuPipelines,
    WebGpuRenderTarget,
};
use lavashell_draw::{
    BackendPreparation, BackendPreparer, DrawError, ProgramLayer, SurfaceBackend, register_backend,
    register_backend_preparer,
};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use lavashell_webgpu::{CanvasFormat, OfferedWebGpuDevice, WebGpuDevice};
use std::sync::Arc;

type CanvasDrawing = dyn SurfaceBackend<WebGpuRenderTarget, CanvasFormat>;

struct WebGpuPipelinePreparer;

impl BackendPreparer for WebGpuPipelinePreparer {
    fn prepare<'a>(
        &'a self,
        registered: &'a Store,
        offered: &'a mut Store,
    ) -> BackendPreparation<'a> {
        Box::pin(async move {
            let Some(device) = offered
                .get::<OfferedWebGpuDevice>()
                .and_then(OfferedWebGpuDevice::device)
                .cloned()
            else {
                return;
            };
            match compile_registered_pipelines(registered, &device).await {
                Ok(pipelines) => {
                    offered.layer(|layer: &mut OfferedWebGpuPipelines| {
                        layer.offer(Arc::new(pipelines));
                    });
                }
                Err(error) => {
                    offered.layer(|layer: &mut OfferedWebGpuPipelines| {
                        layer.fail(Arc::new(error));
                    });
                }
            }
        })
    }
}

pub fn register(store: &mut Store) {
    register_backend::<CanvasDrawing>(
        store,
        BACKEND_NAME,
        ContenderRank::Preferred,
        Arc::new(probe),
    );
    register_backend_preparer(store, Arc::new(WebGpuPipelinePreparer));
}

pub async fn compile_registered_pipelines(
    registered: &Store,
    device: &Arc<WebGpuDevice>,
) -> Result<WebGpuPipelines, DrawError> {
    let programs =
        ProgramLayer::registered_in(registered).map_err(WebGpuDrawError::ReadPrograms)?;
    WebGpuPipelines::compile(device, &programs).await
}

fn probe(_: &Store, offered: &Store) -> ProbeOutcome<Box<CanvasDrawing>, DrawError> {
    let Some(device) = offered
        .get::<OfferedWebGpuDevice>()
        .and_then(OfferedWebGpuDevice::device)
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
    let pipelines =
        match (offered.get::<OfferedWebGpuPipelines>()).and_then(OfferedWebGpuPipelines::state) {
            Some(Ok(pipelines)) => pipelines,
            Some(Err(error)) => return Err(WebGpuDrawError::PreparePipelines(Arc::clone(error))),
            None => return Err(WebGpuDrawError::PipelinesNotOffered),
        };
    if !Arc::ptr_eq(pipelines.device(), device) {
        return Err(WebGpuDrawError::ForeignPipelines);
    }
    WebGpuDrawBackend::new(Arc::clone(pipelines))
}

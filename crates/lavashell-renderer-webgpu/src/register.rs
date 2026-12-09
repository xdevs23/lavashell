// SPDX-License-Identifier: GPL-3.0-only
use crate::state::select_canvas_drawing;
use crate::{StateError, WebGpuBackend};
use lavashell_draw::prepare_backends;
use lavashell_renderer::{RendererFailure, RendererImplementation};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use lavashell_web::{
    RegisteredWebBackend, WebDisplay, WebPage, WebPreparation, WebPreparer, register_web_preparer,
};
use lavashell_webgpu::{OfferedWebGpuDevice, WebGpuAcquireError};
use std::convert;
use std::sync::Arc;

#[derive(Default)]
enum PreparedWebGpu {
    #[default]
    Unavailable,
    Failed(Arc<WebGpuAcquireError>),
    Ready,
}

struct WebGpuPreparer;

impl WebPreparer for WebGpuPreparer {
    fn prepare<'a>(
        &'a self,
        _: &'a WebPage,
        registered: &'a Store,
        offered: &'a mut Store,
    ) -> WebPreparation<'a> {
        Box::pin(async move {
            match lavashell_webgpu::acquire_device().await {
                Ok(acquired) => {
                    let Some(device) = acquired.device().cloned() else {
                        offered.layer(|state: &mut PreparedWebGpu| {
                            *state = PreparedWebGpu::Unavailable;
                        });
                        return;
                    };
                    offered.layer(|layer: &mut OfferedWebGpuDevice| layer.offer(device));
                    prepare_backends(registered, offered).await;
                    offered.layer(|state: &mut PreparedWebGpu| {
                        *state = PreparedWebGpu::Ready;
                    });
                }
                Err(WebGpuAcquireError::Unavailable | WebGpuAcquireError::NoAdapter) => {
                    offered.layer(|state: &mut PreparedWebGpu| {
                        *state = PreparedWebGpu::Unavailable;
                    });
                }
                Err(error) => {
                    offered.layer(|state: &mut PreparedWebGpu| {
                        *state = PreparedWebGpu::Failed(Arc::new(error));
                    });
                }
            }
        })
    }
}

struct WebDisplayRenderer;

impl RendererImplementation<WebDisplay> for WebDisplayRenderer {
    fn renderer_for(
        &self,
        display: &WebDisplay,
        registered: &Arc<Store>,
    ) -> ProbeOutcome<RegisteredWebBackend, RendererFailure> {
        let offered = display.offered();
        match offered.get::<PreparedWebGpu>() {
            None | Some(PreparedWebGpu::Unavailable) => return ProbeOutcome::Unavailable,
            Some(PreparedWebGpu::Failed(error)) => {
                return ProbeOutcome::Failed(RendererFailure::of(StateError::AcquireDevice(
                    Arc::clone(error),
                )));
            }
            Some(PreparedWebGpu::Ready) => {}
        }
        let Some(device) =
            (offered.get::<OfferedWebGpuDevice>()).and_then(OfferedWebGpuDevice::device)
        else {
            return ProbeOutcome::Unavailable;
        };
        let drawing = match select_canvas_drawing(device, registered, offered) {
            Ok(drawing) => drawing,
            Err(error) => return ProbeOutcome::Failed(RendererFailure::of(error)),
        };
        ProbeOutcome::Ready(RegisteredWebBackend::new(
            WebGpuBackend::new(
                Arc::clone(device),
                Arc::clone(registered),
                Arc::clone(offered),
                drawing,
            ),
            convert::identity,
        ))
    }
}

pub fn register(store: &mut Store) {
    register_web_preparer(store, Arc::new(WebGpuPreparer));
    lavashell_renderer::add_renderer::<WebDisplay>(
        store,
        env!("CARGO_PKG_NAME"),
        ContenderRank::Preferred,
        Arc::new(WebDisplayRenderer),
    );
}

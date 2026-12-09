// SPDX-License-Identifier: GPL-3.0-only
use crate::JsException;
use lavashell_actor::Latest;
use std::sync::Arc;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;
use web_sys::{GpuDevice, GpuDeviceLostInfo, GpuDeviceLostReason};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceLossReason {
    Destroyed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceLost {
    Reported {
        reason: DeviceLossReason,
        message: String,
    },
    Rejected(JsException),
}

pub(crate) fn publish_loss(device: &GpuDevice, published: Arc<Latest<DeviceLost>>) {
    let settles_on_loss = device.lost();
    spawn_local(async move { published.publish(device_lost(settles_on_loss.await)) });
}

fn device_lost(settled: Result<GpuDeviceLostInfo, JsValue>) -> DeviceLost {
    match settled {
        Ok(info) => DeviceLost::Reported {
            reason: loss_reason(info.reason()),
            message: info.message(),
        },
        Err(thrown) => DeviceLost::Rejected(JsException::from(thrown)),
    }
}

fn loss_reason(reported: GpuDeviceLostReason) -> DeviceLossReason {
    match reported {
        GpuDeviceLostReason::Destroyed => DeviceLossReason::Destroyed,
        _ => DeviceLossReason::Unknown,
    }
}

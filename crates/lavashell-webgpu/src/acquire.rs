// SPDX-License-Identifier: GPL-3.0-only
use crate::device::DeviceCapabilities;
use crate::features::{feature_names, supported_features};
use crate::limits::requested_limits;
use crate::{
    CanvasFormat, DeviceLimits, JsException, OfferedWebGpuDevice, WebGpuAcquireError, WebGpuDevice,
};
use std::sync::Arc;
use web_sys::GpuDeviceDescriptor;

pub async fn acquire_device() -> Result<OfferedWebGpuDevice, WebGpuAcquireError> {
    let window = web_sys::window().ok_or(WebGpuAcquireError::NoWindow)?;
    let gpu = window.navigator().gpu();
    if gpu.is_undefined() {
        return Err(WebGpuAcquireError::Unavailable);
    }
    let adapter = (gpu.request_adapter().await)
        .map_err(|thrown| WebGpuAcquireError::RequestAdapter(JsException::from(thrown)))?
        .into_option()
        .ok_or(WebGpuAcquireError::NoAdapter)?;
    let descriptor = GpuDeviceDescriptor::new();
    let adapter_features =
        supported_features(&adapter.features()).map_err(WebGpuAcquireError::AdapterFeatures)?;
    descriptor.set_required_features(&feature_names(adapter_features)?);
    descriptor.set_required_limits(&requested_limits(&adapter.limits())?);
    let device = (adapter.request_device_with_descriptor(&descriptor).await)
        .map_err(|thrown| WebGpuAcquireError::RequestDevice(JsException::from(thrown)))?;
    let capabilities = DeviceCapabilities {
        limits: DeviceLimits::read(&device.limits())?,
        features: supported_features(&device.features())
            .map_err(WebGpuAcquireError::DeviceFeatures)?,
        preferred_canvas_format: CanvasFormat::from_raw(gpu.get_preferred_canvas_format())
            .ok_or(WebGpuAcquireError::CanvasFormat)?,
    };
    Ok(OfferedWebGpuDevice::from(Arc::new(WebGpuDevice::new(
        device,
        capabilities,
    ))))
}

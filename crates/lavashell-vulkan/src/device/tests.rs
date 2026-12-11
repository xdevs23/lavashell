// SPDX-License-Identifier: GPL-3.0-only
use super::{Device, DeviceRequest};
use crate::{Error, Features, Instance, InstanceRequest};
use ash::vk;
use lavashell_test_ash::SoleDeviceError;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum DeviceTestError {
    #[error(transparent)]
    Vulkan(#[from] Error),
    #[error(transparent)]
    SoleDevice(#[from] SoleDeviceError),
}

fn open_device() -> Result<Arc<Device>, DeviceTestError> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[],
    })?;
    let (physical, queue_family) = crate::tests::sole_graphics_device(&instance)?;
    Ok(Device::create(
        physical,
        &DeviceRequest {
            queue_family,
            extensions: &[],
            features: Features::default(),
        },
    )?)
}

#[test]
fn observe_result_marks_the_device_lost_only_on_device_lost() -> Result<(), DeviceTestError> {
    let device = open_device()?;
    assert!(!device.is_lost());
    assert_eq!(device.observe_result(Ok(())), Ok(()));
    assert!(!device.is_lost());
    assert_eq!(
        device.observe_result(Err::<(), vk::Result>(vk::Result::ERROR_OUT_OF_HOST_MEMORY)),
        Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY)
    );
    assert!(!device.is_lost());
    assert_eq!(
        device.observe_result(Err::<(), vk::Result>(vk::Result::ERROR_DEVICE_LOST)),
        Err(vk::Result::ERROR_DEVICE_LOST)
    );
    assert!(device.is_lost());
    assert_eq!(device.observe_result(Ok(())), Ok(()));
    assert!(device.is_lost());
    Ok(())
}

#[test]
fn with_queue_marks_the_device_lost_when_a_queue_call_returns_device_lost()
-> Result<(), DeviceTestError> {
    let device = open_device()?;
    assert!(!device.is_lost());
    assert_eq!(
        device.with_queue(|_queue| {
            assert!(!device.is_lost());
            Err::<(), vk::Result>(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
        }),
        Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
    );
    assert!(!device.is_lost());
    assert_eq!(
        device.with_queue(|_queue| Err::<(), vk::Result>(vk::Result::ERROR_DEVICE_LOST)),
        Err(vk::Result::ERROR_DEVICE_LOST)
    );
    assert!(device.is_lost());
    assert_eq!(device.with_queue(|_queue| Ok(())), Ok(()));
    assert!(device.is_lost());
    Ok(())
}

#[test]
fn note_status_marks_the_device_lost_only_on_device_lost() -> Result<(), DeviceTestError> {
    let device = open_device()?;
    device.note_status(vk::Result::SUCCESS);
    device.note_status(vk::Result::ERROR_OUT_OF_DATE_KHR);
    assert!(!device.is_lost());
    device.note_status(vk::Result::ERROR_DEVICE_LOST);
    assert!(device.is_lost());
    device.note_status(vk::Result::SUCCESS);
    assert!(device.is_lost());
    Ok(())
}

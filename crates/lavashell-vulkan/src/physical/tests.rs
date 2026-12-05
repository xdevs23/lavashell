// SPDX-License-Identifier: GPL-3.0-only
use super::MemoryBudgetSupport;
use crate::tests::sole_graphics_device;
use crate::{Error, Instance, InstanceRequest};
use ash::vk;
use lavashell_test_ash::SoleDeviceError;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum PhysicalTestFailure {
    #[error(transparent)]
    Vulkan(#[from] Error),
    #[error(transparent)]
    SoleDevice(#[from] SoleDeviceError),
}

fn create_instance() -> Result<Arc<Instance>, Error> {
    Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[],
    })
}

#[test]
fn a_memory_budget_support_of_another_physical_device_is_refused() -> Result<(), PhysicalTestFailure>
{
    let instance = create_instance()?;
    let (physical, _queue_family) = sole_graphics_device(&instance)?;
    let another_device = MemoryBudgetSupport {
        instance: Arc::clone(&instance),
        device: vk::PhysicalDevice::null(),
    };
    assert!(matches!(
        physical.memory_budget_with(&another_device),
        Err(Error::ForeignObject)
    ));
    Ok(())
}

#[test]
fn a_memory_budget_support_of_the_same_handle_on_another_instance_is_refused()
-> Result<(), PhysicalTestFailure> {
    let instance = create_instance()?;
    let (physical, _queue_family) = sole_graphics_device(&instance)?;
    let another_instance = MemoryBudgetSupport {
        instance: create_instance()?,
        device: physical.handle(),
    };
    assert!(matches!(
        physical.memory_budget_with(&another_instance),
        Err(Error::ForeignObject)
    ));
    Ok(())
}

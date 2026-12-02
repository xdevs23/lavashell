// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawError;
use crate::pipelines::WORKING_FORMAT;
use ash::vk;
use lavashell_draw::{DrawError, ProgramRegisteredTwice, ScalarError};
use lavashell_vulkan::{
    ColorFormat, Commands, Device, Features, Image, ImageDescription, RenderTarget, TestDeviceError,
};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub(crate) enum DeviceTestFailure {
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error(transparent)]
    Backend(#[from] VulkanDrawError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Programs(#[from] ProgramRegisteredTwice),
    #[error(transparent)]
    TestDevice(#[from] TestDeviceError),
    #[error(transparent)]
    ThreadCpuClock(#[from] lavashell_draw::ThreadCpuClockError),
    #[error(transparent)]
    Untimed(#[from] lavashell_draw::UntimedPasses),
    #[error("a test value is outside the integer range of the type it is converted to")]
    IntegerRange(#[from] std::num::TryFromIntError),
    #[error("the process has used up its glyph face ids")]
    FaceIdsUsedUp,
    #[error("the process has used up its image ids")]
    ImageIdsUsedUp,
    #[error("the test finds no {0}")]
    Missing(&'static str),
}

pub(crate) fn open_test_device() -> Result<Arc<Device>, DeviceTestFailure> {
    open_test_device_with(Features::default())
}

pub(crate) fn open_test_device_with(features: Features) -> Result<Arc<Device>, DeviceTestFailure> {
    let (device, _unread_messages) = lavashell_vulkan::open_test_device(features)?;
    Ok(device)
}

const WORKING_SPACE: vk::ColorSpaceKHR = vk::ColorSpaceKHR::BT2020_LINEAR_EXT;

pub(crate) fn create_render_target(
    device: &Arc<Device>,
    extent: vk::Extent2D,
) -> Result<RenderTarget, DeviceTestFailure> {
    let image = Image::new(
        device,
        &ImageDescription {
            format: WORKING_FORMAT.format(),
            extent,
            usage: vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
        },
    )?;
    let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&image, resting)?;
    let (created, target) =
        (recording.finish()?).submit_as_render_target(&image, resting, WORKING_SPACE)?;
    let _idle_commands: Commands = created.reclaim()?;
    Ok(target)
}

pub(crate) fn copy_offset_alignment(
    device: &Device,
    format: ColorFormat,
) -> Result<usize, DeviceTestFailure> {
    let alignment = (device.buffer_offset_alignment().for_format(format))
        .map_err(lavashell_vulkan::Error::from)?;
    Ok(usize::try_from(alignment.get())?)
}

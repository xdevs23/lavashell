// SPDX-License-Identifier: GPL-3.0-only
use ash::vk;
use lavashell_vulkan::Error;
use std::num::TryFromIntError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadbackStep {
    CreateBuffer,
    AllocateMemory,
    BindMemory,
    CreateCommandPool,
    AllocateCommands,
    ResetCommands,
    BeginCommands,
    EndCommands,
    CreateFence,
    ResetFence,
    Submit,
    WaitForCopy,
    MapMemory,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadbackError {
    #[error("cannot open the reader device")]
    OpenReader(#[source] Error),
    #[error("a readable image needs the {missing:?} usage")]
    Usage { missing: vk::ImageUsageFlags },
    #[error("a readable image of {width}x{height} pixels holds no pixel")]
    EmptyExtent { width: u32, height: u32 },
    #[error("cannot create the readable image on the reader device")]
    CreateImage(#[source] Error),
    #[error("cannot release the readable image from the reader device")]
    ReleaseFromReader(#[source] Error),
    #[error("cannot import the readable image on the device that draws into it")]
    ImportImage(#[source] Error),
    #[error("{found} bytes cannot fill a readable image of {expected} bytes")]
    UploadLength {
        expected: vk::DeviceSize,
        found: usize,
    },
    #[error("cannot fill the readable image")]
    Fill(#[source] Error),
    #[error("the readable target holds a render target it did not make")]
    TargetReplaced,
    #[error("cannot check which image the render target of the readable target draws into")]
    CheckTarget(#[source] Error),
    #[error("the held image was not handed back to the reader")]
    HeldImageNotReturned,
    #[error("the held image belongs to another readable held image")]
    ForeignHeldImage,
    #[error("cannot hand the held image back to the reader")]
    HandBackHeldImage(#[source] Error),
    #[error("the host image was already handed to a frame")]
    HostImageHandedOut,
    #[error("a frame or its commands still hold the image of the readable host image")]
    HostImageStillHeld,
    #[error("the readable image belongs to another reader")]
    ForeignImage,
    #[error("cannot wait for the device that draws into the readable image")]
    WaitForDrawing(#[source] Error),
    #[error("cannot tell whether the hosted target was drawn")]
    HostedStage(#[source] Error),
    #[error("cannot hand the readable image to the reader")]
    HandToReader(#[source] Error),
    #[error("cannot hand the readable image back to the device that draws into it")]
    HandBack(#[source] Error),
    #[error("the reader device has no host-visible coherent memory for a readback buffer")]
    MemoryType,
    #[error("the driver allocated no command buffer for the readback")]
    NoCommandBuffer,
    #[error("the {bytes} bytes of the readback do not fit in the address space of the host")]
    Length {
        bytes: vk::DeviceSize,
        #[source]
        source: TryFromIntError,
    },
    #[error("the readback failed at {step:?}")]
    Vulkan {
        step: ReadbackStep,
        #[source]
        source: vk::Result,
    },
}

impl ReadbackError {
    pub(crate) fn at(step: ReadbackStep) -> impl FnOnce(vk::Result) -> Self {
        move |source| Self::Vulkan { step, source }
    }
}

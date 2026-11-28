// SPDX-License-Identifier: GPL-3.0-only

mod buffer;
mod color_format;
mod commands;
mod device;
mod error;
mod export;
mod extensions;
mod fd;
mod feature_requests;
mod headless;
mod image;
mod image_memory;
mod instance;
mod memory_type;
mod offered_device;
mod ownership;
mod physical;
mod submission;
mod surface;
mod swapchain;
mod sync;
mod timer;

#[cfg(test)]
mod tests;

pub use buffer::{Buffer, BufferDescription, BufferError, BufferMemoryKind, BufferUse, BufferUses};
pub use commands::{
    Commands, CopyError, CopyExtent, ImageState, QueueFamily, Recorded, Recording, Submitted,
};
pub use device::{Device, DeviceRequest, HostDevice};
pub use error::Error;
pub use export::{ExportableImage, OpaqueFdExport};
pub use extensions::{ExtensionSet, Extensions};
pub use feature_requests::{DeviceFeatureRequests, RequestableFeature};
pub use headless::HeadlessWindow;
pub use image::{Image, ImageDescription, ImageFormat};
pub use image_memory::{Allocation, ImageMemory, Sharing};
pub use instance::{HostInstance, Instance, InstanceRequest};
pub use offered_device::OfferedDevice;
pub use ownership::KeepAlive;
pub use physical::{DeviceFeature, Features, HeapBudget, PhysicalDevice};
pub use submission::{Submission, SyncFdSignal};
pub use surface::{Presentation, Surface, Window};
pub use swapchain::{
    Acquisition, Chromaticity, Fit, MasteringDisplay, Presented, Swapchain, SwapchainProperty,
    SwapchainRequest,
};
pub use sync::{Semaphore, Status};
pub use timer::{GpuTimer, Reading, RunningTimer, StoppedTimer};

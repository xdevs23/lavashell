// SPDX-License-Identifier: GPL-3.0-only

mod buffer;
mod color_format;
mod commands;
mod debug_messenger;
mod descriptor;
mod device;
mod error;
mod export;
mod extensions;
mod external_release;
mod fd;
mod feature_requests;
mod foreign_memory;
mod headless;
mod host_image;
mod image;
mod image_memory;
mod image_view;
mod instance;
mod memory_type;
mod offered_device;
mod ownership;
mod physical;
mod pipeline;
mod pipeline_cache;
mod render_pass;
mod shader;
mod submission;
mod surface;
mod swapchain;
mod sync;
mod timer;
mod wayland;

#[cfg(test)]
mod tests;

pub use buffer::{Buffer, BufferDescription, BufferError, BufferMemoryKind, BufferUse, BufferUses};
pub use color_format::ColorFormat;
pub use commands::{
    Commands, CopyError, CopyExtent, CopyRegion, ImageState, QueueFamily, Recorded, Recording,
    RenderPassRecording, RenderTarget, Submitted,
};
pub use debug_messenger::DebugMessenger;
pub use descriptor::{
    DescriptorBinding, DescriptorError, DescriptorKind, DescriptorPool, DescriptorSet,
    DescriptorSetLayout, SampledLayout,
};
pub use device::{Device, DeviceRequest, HostDevice};
pub use error::Error;
pub use export::{ExportableImage, OpaqueFdExport};
pub use extensions::{ExtensionSet, Extensions};
pub use external_release::{ExternalRelease, HeldImage, ImportedImage, PendingExternalRelease};
pub use feature_requests::{DeviceFeatureRequests, RequestableFeature};
pub use foreign_memory::{
    ForeignFormat, ForeignHandle, ForeignMemory, ForeignMemoryDescription, ForeignSampling,
    ImportableForeign,
};
pub use headless::HeadlessWindow;
pub use host_image::HostImage;
pub use image::{Image, ImageDescription, ImageFormat};
pub use image_view::{ImageView, Sampler, ViewError};
pub use instance::{HostInstance, Instance, InstanceRequest};
pub use offered_device::OfferedDevice;
pub use ownership::KeepAlive;
pub use physical::{DeviceFeature, Features, HeapBudget, PhysicalDevice};
pub use pipeline::{
    Blend, BlendEquation, BlendFactor, BlendOp, GraphicsPipeline, GraphicsPipelineSpec,
    PipelineError, PipelineLayout, PushConstantRange,
};
pub use pipeline_cache::{OfferedPipelineCache, PipelineCache};
pub use render_pass::{
    AttachmentLayout, AttachmentLoad, ColorAttachment, Framebuffer, PassError, RenderPass,
};
pub use shader::{ShaderError, ShaderModule, ShaderStage, ShaderStages, ValidatedShaderWords};
pub use submission::{Submission, SyncFdSignal};
pub use surface::{Presentation, Surface, Window};
pub use swapchain::{
    AcquiredImage, Acquisition, Chromaticity, FinishedDrawing, Fit, MasteringDisplay, Presented,
    Swapchain, SwapchainProperty, SwapchainRequest,
};
pub use sync::{Semaphore, Status};
pub use timer::{GpuTimer, Reading, RunningTimer, StoppedTimer};
pub use wayland::{WaylandDisplay, WaylandWindow};

// SPDX-License-Identifier: GPL-3.0-only

mod bound_external;
mod buffer;
mod buffer_offset_alignment;
mod color_format;
mod commands;
mod debug_messenger;
mod descriptor;
mod device;
mod device_identity;
mod discardable_image;
mod error;
mod export;
mod extensions;
mod external_release;
mod external_sampler;
mod fd;
mod feature_requests;
mod foreign_memory;
mod headless;
mod host_image;
mod image;
mod image_memory;
mod image_support;
mod image_view;
mod instance;
mod layout_access;
mod lent_release;
mod memory_type;
mod offered_device;
#[cfg(feature = "test-support")]
mod opaque_fd_foreign_memory;
mod ownership;
mod physical;
mod pipeline;
mod pipeline_cache;
mod recordable_image;
mod render_pass;
mod render_target_claim;
mod sampler_conversion;
mod shader;
mod shader_calibration;
mod signaled_semaphore;
#[cfg(any(test, feature = "test-support"))]
mod spirv_val;
mod submission;
mod surface;
mod swapchain;
mod sync;
#[cfg(any(test, feature = "test-support"))]
mod test_device;
mod timer;
mod wayland;

#[cfg(test)]
mod tests;

pub use bound_external::BoundExternalImage;
pub use buffer::{Buffer, BufferDescription, BufferError, BufferMemoryKind, BufferUse, BufferUses};
pub use buffer_offset_alignment::BufferOffsetAlignment;
pub use color_format::ColorFormat;
#[cfg(feature = "test-support")]
pub use commands::ExternalEncoding;
pub use commands::{
    BufferRangeCopy, Commands, CopyError, CopyExtent, CopyRegion, ExternalBindings, ImageState,
    QueueFamily, Recorded, Recording, RenderPassRecording, RenderTarget, RenderTargetError,
    ResidentImage, Submitted,
};
pub use debug_messenger::DebugMessenger;
pub use descriptor::{
    DescriptorBinding, DescriptorError, DescriptorKind, DescriptorPool, DescriptorSet,
    DescriptorSetLayout, ImmutablySampled, SampledLayout,
};
pub use device::{Device, DeviceRequest, HostDevice, MemoryInUse};
pub use device_identity::DeviceIdentity;
pub use discardable_image::DiscardableImage;
pub use error::Error;
pub use export::{ExportableImage, OpaqueFdExport};
pub use extensions::{ExtensionSet, Extensions};
pub use external_release::{ExternalRelease, HeldImage, ImportedImage, PendingExternalRelease};
pub use external_sampler::{ExternalSampler, ExternalSampling};
pub use feature_requests::{DeviceFeatureRequests, RequestableFeature};
pub use foreign_memory::{
    ForeignFormat, ForeignHandle, ForeignMemory, ForeignMemoryDescription, ForeignSampling,
    ImportableForeign,
};
pub use headless::HeadlessWindow;
pub use host_image::{HostImage, HostOwnedImage};
pub use image::{Image, ImageDescription, ImageFormat};
pub use image_view::{ImageView, Sampler, ViewError};
pub use instance::{HostInstance, Instance, InstanceRequest};
pub use lent_release::{LentRelease, PendingReturn, ReleaseLender};
pub use offered_device::OfferedDevice;
#[cfg(feature = "test-support")]
pub use opaque_fd_foreign_memory::OpaqueFdForeignMemory;
pub use ownership::KeepAlive;
pub use physical::{DeviceFeature, Features, HeapBudget, MemoryBudgetSupport, PhysicalDevice};
pub use pipeline::{
    Blend, BlendEquation, BlendFactor, BlendOp, GraphicsPipeline, GraphicsPipelineSpec,
    PipelineError, PipelineLayout, PushConstantRange,
};
pub use pipeline_cache::{CopiedPipelineCache, OfferedPipelineCache, PipelineCache};
pub use recordable_image::{RecordableImage, RecordedImage};
#[cfg(any(test, feature = "test-support"))]
pub use render_pass::RenderAreaGranularity;
pub use render_pass::{
    AttachmentLayout, AttachmentLoad, ColorAttachment, Framebuffer, PassError, RenderPass,
    RenderTargetFramebuffer,
};
pub use sampler_conversion::{ConversionKey, SamplerConversion};
pub use shader::{
    CombineSamplerError, ImageSamplerPair, PairRole, ResourceSlot, ShaderError, ShaderModule,
    ShaderStage, ShaderStages, ValidatedShaderWords,
};
pub use shader_calibration::{MeasuredShaderCalibration, OfferedShaderCalibration};
pub use signaled_semaphore::SignaledSemaphore;
#[cfg(any(test, feature = "test-support"))]
pub use spirv_val::{SpirvValError, validate_with_spirv_val};
pub use submission::{Submission, SyncFdSignal};
pub use surface::{Presentation, Surface, Window};
pub use swapchain::{
    AcquiredImage, Acquisition, Chromaticity, FinishedDrawing, Fit, MasteringDisplay, Presented,
    Swapchain, SwapchainProperty, SwapchainRequest,
};
pub use sync::{Semaphore, Status};
#[cfg(any(test, feature = "test-support"))]
pub use test_device::{
    TestDeviceError, open_test_device, open_test_device_with_forced_render_area_granularity,
    sole_graphics_device,
};
pub use timer::{GpuTimer, SpanEdge, SpanTime, TimestampClock};
pub use wayland::{WaylandDisplay, WaylandWindow};

// SPDX-License-Identifier: GPL-3.0-only
#![cfg(target_arch = "wasm32")]
#![forbid(unsafe_code)]

mod acquire;
mod binding;
mod buffer;
mod canvas;
mod commands;
mod device;
mod dynamic_uniforms;
mod error;
mod features;
mod flags;
mod js_number;
mod limits;
mod loss;
mod offered_device;
mod pipeline;
mod render_target;
mod sampler;
mod shader;
mod texture;
mod uncaptured;

pub use acquire::acquire_device;
pub use binding::{
    BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutEntry, BindingLayout,
    BindingResource, BufferBindingKind, BufferOffset, PipelineLayout, STORAGE_BINDING_ALIGNMENT,
    SampledTextureKind, SamplerBindingKind,
};
pub use buffer::{Buffer, BufferDescription, BufferUse, BufferUses, BufferWrite};
pub use canvas::{CanvasAlphaMode, CanvasConfiguration, CanvasFormat, WebGpuCanvasSurface};
pub use commands::{
    BufferCopy, ClearColor, ColorLoad, CommandBuffer, CommandRecording, RenderPass, TexelCopy,
};
pub use device::WebGpuDevice;
pub use dynamic_uniforms::{DynamicOffset, UniformBlockLayout, UniformBlocks};
pub use error::{ExceptionName, JsException, WebGpuAcquireError, WebGpuError};
pub use features::{DeviceFeature, DeviceFeatures};
pub use limits::{DeviceLimit, DeviceLimits};
pub use loss::{DeviceLossReason, DeviceLost};
pub use offered_device::OfferedWebGpuDevice;
pub use pipeline::{
    Blend, BlendEquation, BlendFactor, BlendOp, ColorTarget, PrimitiveTopology, RenderPipeline,
    RenderPipelineDescription, ShaderEntry,
};
pub use render_target::{TargetPixels, WebGpuRenderTarget};
pub use sampler::{AddressMode, Filter, Sampler, SamplerDescription};
pub use shader::{ShaderModule, ShaderStage, ShaderStages};
pub use texture::{
    TexelOrigin, TexelRegion, Texture, TextureDescription, TextureFormat, TextureSize, TextureUse,
    TextureUses, TextureView, TextureWrite,
};
pub use uncaptured::{UncapturedError, UncapturedErrorKind};

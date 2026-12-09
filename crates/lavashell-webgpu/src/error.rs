// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    BufferUse, BufferUses, DeviceFeature, DeviceLimit, TexelRegion, TextureFormat, TextureSize,
    TextureUse, TextureUses,
};
use std::num::{NonZeroU32, NonZeroU64, TryFromIntError};
use wasm_bindgen::{JsCast, JsValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionName {
    TypeError,
    RangeError,
    OperationError,
    InvalidStateError,
    AbortError,
    SecurityError,
    GpuPipelineError,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JsException {
    #[error("{name:?}: {message}")]
    Error {
        name: ExceptionName,
        message: String,
    },
    #[error("the script threw a value that is not an error")]
    NotAnError,
}

impl From<JsValue> for JsException {
    fn from(thrown: JsValue) -> Self {
        thrown
            .dyn_ref::<js_sys::Error>()
            .map_or(Self::NotAnError, |error| Self::Error {
                name: exception_name(&String::from(error.name())),
                message: String::from(error.message()),
            })
    }
}

fn exception_name(name: &str) -> ExceptionName {
    match name {
        "TypeError" => ExceptionName::TypeError,
        "RangeError" => ExceptionName::RangeError,
        "OperationError" => ExceptionName::OperationError,
        "InvalidStateError" => ExceptionName::InvalidStateError,
        "AbortError" => ExceptionName::AbortError,
        "SecurityError" => ExceptionName::SecurityError,
        "GPUPipelineError" => ExceptionName::GpuPipelineError,
        _ => ExceptionName::Unknown,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WebGpuAcquireError {
    #[error("the page runs without a window")]
    NoWindow,
    #[error("the browser offers no GPU interface")]
    Unavailable,
    #[error("cannot request a GPU adapter")]
    RequestAdapter(#[source] JsException),
    #[error("the browser offers no GPU adapter")]
    NoAdapter,
    #[error("cannot list the features of the GPU adapter")]
    AdapterFeatures(#[source] JsException),
    #[error("the browser names the feature {0:?} with a value that is not text")]
    FeatureName(DeviceFeature),
    #[error("cannot build the limits requested from the GPU adapter")]
    RequestedLimits(#[source] JsException),
    #[error("cannot request a GPU device")]
    RequestDevice(#[source] JsException),
    #[error("cannot list the features of the GPU device")]
    DeviceFeatures(#[source] JsException),
    #[error("the GPU device reports {0:?} outside the range the limit takes")]
    Limit(DeviceLimit),
    #[error("the browser prefers a canvas format outside the formats a canvas takes")]
    CanvasFormat,
}

#[derive(Debug, thiserror::Error)]
pub enum WebGpuError {
    #[error("a buffer needs at least one use, but the description lists none")]
    BufferWithoutUse,
    #[error("the buffer of {size} bytes exceeds the {limit} bytes the device allows")]
    BufferSize { size: u64, limit: u64 },
    #[error("the buffer size {size} is beyond the integers that script numbers hold exactly")]
    BufferSizeNumber {
        size: u64,
        #[source]
        source: js_sys::TryFromIntError,
    },
    #[error("cannot create a buffer")]
    CreateBuffer(#[source] JsException),
    #[error("the operation needs a buffer with {required:?}, and the buffer has {uses:?}")]
    MissingBufferUse {
        required: BufferUse,
        uses: BufferUses,
    },
    #[error("the bytes written to a buffer are more than a buffer size holds")]
    BufferWriteLength(#[source] TryFromIntError),
    #[error(
        "a write of {length} bytes at offset {offset} is not aligned to {} bytes",
        crate::buffer::WRITE_ALIGNMENT
    )]
    BufferWriteAlignment { offset: u64, length: u64 },
    #[error(
        "a write of {length} bytes at offset {offset} reaches beyond the buffer of {size} bytes"
    )]
    BufferWriteRange {
        offset: u64,
        length: u64,
        size: NonZeroU64,
    },
    #[error("the write offset {offset} is beyond the integers that script numbers hold exactly")]
    BufferWriteOffsetNumber {
        offset: u64,
        #[source]
        source: js_sys::TryFromIntError,
    },
    #[error("cannot write to a buffer")]
    WriteBuffer(#[source] JsException),
    #[error("the uniform block size {size} exceeds the {limit} bytes a binding allows")]
    UniformBlockSize { size: NonZeroU64, limit: u64 },
    #[error("the uniform block size {0} rounded up to the offset alignment overflows")]
    UniformBlockStrideOverflow(NonZeroU64),
    #[error("the uniform block stride does not fit a size on this host")]
    UniformBlockStride(#[source] TryFromIntError),
    #[error("a uniform block is longer than a size on this host")]
    UniformBlockLength(#[source] TryFromIntError),
    #[error("the uniform block of {length} bytes is longer than the block size {block_size}")]
    UniformBlockTooLong { length: u64, block_size: NonZeroU64 },
    #[error("the uniform blocks overflow the memory of this host")]
    UniformBlocksOverflow,
    #[error("the uniform blocks reach beyond the offsets a dynamic binding takes")]
    DynamicOffsetRange(#[source] TryFromIntError),
    #[error("the uniform blocks were staged for another block size or stride")]
    UniformBlocksOfOtherLayout,
    #[error("a texture needs at least one use, but the description lists none")]
    TextureWithoutUse,
    #[error("the texture of {size:?} exceeds the {limit} texels per side the device allows")]
    TextureSize { size: TextureSize, limit: u32 },
    #[error("cannot create a texture")]
    CreateTexture(#[source] JsException),
    #[error("cannot create a view of a texture")]
    CreateTextureView(#[source] JsException),
    #[error("the operation needs a texture with {required:?}, and the texture has {uses:?}")]
    MissingTextureUse {
        required: TextureUse,
        uses: TextureUses,
    },
    #[error("the region {region:?} reaches beyond the texture of {texture:?}")]
    TexelRegion {
        region: TexelRegion,
        texture: TextureSize,
    },
    #[error("a row of {width} texels in {format:?} takes more bytes than a copy describes")]
    TexelRowBytes {
        width: NonZeroU32,
        format: TextureFormat,
    },
    #[error("the texels of a region of {size:?} in {format:?} take {expected} bytes, not {actual}")]
    TexelBytes {
        size: TextureSize,
        format: TextureFormat,
        expected: u64,
        actual: usize,
    },
    #[error("cannot write to a texture")]
    WriteTexture(#[source] JsException),
    #[error("a copy from {source_format:?} to {destination_format:?} needs matching formats")]
    CopyFormats {
        source_format: TextureFormat,
        destination_format: TextureFormat,
    },
    #[error("cannot copy between textures")]
    CopyTexture(#[source] JsException),
    #[error("a copy between buffers reads and writes the same buffer")]
    BufferCopyWithinOneBuffer,
    #[error(
        "a copy of {size} bytes from offset {source_offset} to offset {destination_offset} is not aligned to {} bytes",
        crate::buffer::COPY_ALIGNMENT
    )]
    BufferCopyAlignment {
        source_offset: u64,
        destination_offset: u64,
        size: NonZeroU64,
    },
    #[error(
        "a copy of {size} bytes at offset {offset} reaches beyond the buffer of {buffer_size} bytes"
    )]
    BufferCopyRange {
        offset: u64,
        size: NonZeroU64,
        buffer_size: NonZeroU64,
    },
    #[error(
        "the copy offset or size {value} is beyond the integers that script numbers hold exactly"
    )]
    BufferCopyNumber {
        value: u64,
        #[source]
        source: js_sys::TryFromIntError,
    },
    #[error("cannot copy between buffers")]
    CopyBuffer(#[source] JsException),
    #[error("a bind group binds {binding}, which its layout does not lay out")]
    BindingOutsideLayout { binding: u32 },
    #[error("a bind group binds {binding} more than once")]
    BindingRepeated { binding: u32 },
    #[error("a bind group leaves {binding} of its layout unbound")]
    BindingMissing { binding: u32 },
    #[error("a bind group binds a resource of another kind than its layout lays out at {binding}")]
    BindingResourceKind { binding: u32 },
    #[error("a buffer binding of {size} bytes exceeds the {limit} bytes the device binds at once")]
    BufferBindingSize { size: NonZeroU64, limit: u64 },
    #[error(
        "a buffer binding of {size} bytes at offset {offset} is not aligned to the offset alignment {offset_alignment} or the size alignment of its kind"
    )]
    BufferBindingAlignment {
        offset: u64,
        size: NonZeroU64,
        offset_alignment: u32,
    },
    #[error(
        "a buffer binding of {size} bytes at offset {offset} reaches beyond the buffer of {buffer_size} bytes"
    )]
    BufferBindingRange {
        offset: u64,
        size: NonZeroU64,
        buffer_size: NonZeroU64,
    },
    #[error("the offset or size of a buffer binding is beyond the integers script numbers hold")]
    BindingRangeNumber(#[source] js_sys::TryFromIntError),
    #[error("cannot create a bind group layout")]
    CreateBindGroupLayout(#[source] JsException),
    #[error("cannot create a render pipeline")]
    CreateRenderPipeline(#[source] JsException),
    #[error("the blend reads the second source, and the device lacks dual-source blending")]
    MissingDualSourceBlending,
    #[error("the device cannot blend into {0:?}")]
    BlendFormat(TextureFormat),
    #[error("the dynamic offsets are more than a render pass takes")]
    DynamicOffsetCount(#[source] TryFromIntError),
    #[error("cannot set a bind group in a render pass")]
    SetBindGroup(#[source] JsException),
    #[error("cannot begin a render pass")]
    BeginRenderPass(#[source] JsException),
    #[error("cannot get a context from the canvas")]
    CanvasContext(#[source] JsException),
    #[error("the canvas already holds a context of another kind")]
    CanvasContextTaken,
    #[error("cannot configure the canvas")]
    ConfigureCanvas(#[source] JsException),
    #[error("the canvas has no configuration")]
    CanvasNotConfigured,
    #[error("cannot get the current texture of the canvas")]
    CurrentCanvasTexture(#[source] JsException),
    #[error("the current texture of the canvas has no texels")]
    EmptyCanvasTexture,
}

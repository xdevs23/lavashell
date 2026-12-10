// SPDX-License-Identifier: GPL-3.0-only
use crate::flags::flag_bits;
use crate::{DeviceLimits, JsException, WebGpuDevice, WebGpuError};
use lavashell_enum_values::{FlagSet, flag_set};
use send_wrapper::SendWrapper;
use std::num::NonZeroU32;
use std::sync::Arc;
use web_sys::{
    GpuExtent3dDict, GpuOrigin3dDict, GpuTexelCopyBufferLayout, GpuTexelCopyTextureInfo,
    GpuTexture, GpuTextureDescriptor, GpuTextureFormat, GpuTextureView, gpu_texture_usage,
};

flag_set!(
    pub enum TextureUse in TextureUses {
        CopySource,
        CopyDestination,
        Sampled,
        Storage,
        RenderAttachment,
    }
    pub const ALL;
);

impl TextureUse {
    fn usage_bit(self) -> u32 {
        match self {
            Self::CopySource => gpu_texture_usage::COPY_SRC,
            Self::CopyDestination => gpu_texture_usage::COPY_DST,
            Self::Sampled => gpu_texture_usage::TEXTURE_BINDING,
            Self::Storage => gpu_texture_usage::STORAGE_BINDING,
            Self::RenderAttachment => gpu_texture_usage::RENDER_ATTACHMENT,
        }
    }
}

pub(crate) fn texture_usage(uses: TextureUses) -> u32 {
    flag_bits(uses, TextureUse::usage_bit)
}

pub(crate) fn require_texture_shape(
    size: TextureSize,
    uses: TextureUses,
    limits: &DeviceLimits,
) -> Result<(), WebGpuError> {
    if uses.is_empty() {
        return Err(WebGpuError::TextureWithoutUse);
    }
    let limit = limits.max_texture_dimension_2d;
    if size.width.get() > limit || size.height.get() > limit {
        return Err(WebGpuError::TextureSize { size, limit });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    Rgba8Unorm,
    Rgba8UnormSrgb,
    Bgra8Unorm,
    R8Unorm,
    R16Float,
    Rgba16Float,
    Rgba32Float,
}

impl TextureFormat {
    // https://www.w3.org/TR/webgpu/#plain-color-formats
    #[must_use]
    pub const fn bytes_per_texel(self) -> u32 {
        match self {
            Self::R8Unorm => 1,
            Self::R16Float => 2,
            Self::Rgba8Unorm | Self::Rgba8UnormSrgb | Self::Bgra8Unorm => 4,
            Self::Rgba16Float => 8,
            Self::Rgba32Float => 16,
        }
    }

    pub(crate) fn raw(self) -> GpuTextureFormat {
        match self {
            Self::Rgba8Unorm => GpuTextureFormat::Rgba8unorm,
            Self::Rgba8UnormSrgb => GpuTextureFormat::Rgba8unormSrgb,
            Self::Bgra8Unorm => GpuTextureFormat::Bgra8unorm,
            Self::R8Unorm => GpuTextureFormat::R8unorm,
            Self::R16Float => GpuTextureFormat::R16float,
            Self::Rgba16Float => GpuTextureFormat::Rgba16float,
            Self::Rgba32Float => GpuTextureFormat::Rgba32float,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureSize {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

impl TextureSize {
    pub(crate) fn extent(self) -> GpuExtent3dDict {
        let extent = GpuExtent3dDict::new(self.width.get());
        extent.set_height(self.height.get());
        extent
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TexelOrigin {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TexelRegion {
    pub origin: TexelOrigin,
    pub size: TextureSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureDescription {
    pub format: TextureFormat,
    pub size: TextureSize,
    pub uses: TextureUses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextureOwner {
    Device,
    CanvasContext,
}

pub struct Texture {
    raw: SendWrapper<GpuTexture>,
    device: Arc<WebGpuDevice>,
    owner: TextureOwner,
    format: TextureFormat,
    size: TextureSize,
    uses: TextureUses,
}

pub struct TextureWrite<'a> {
    texture: &'a Texture,
    region: TexelRegion,
    layout: GpuTexelCopyBufferLayout,
    texels: &'a [u8],
}

pub struct TextureView {
    raw: SendWrapper<GpuTextureView>,
    format: TextureFormat,
}

impl Texture {
    pub fn new(
        device: &Arc<WebGpuDevice>,
        description: TextureDescription,
    ) -> Result<Self, WebGpuError> {
        let TextureDescription { format, size, uses } = description;
        require_texture_shape(size, uses, device.limits())?;
        let descriptor = GpuTextureDescriptor::new_with_gpu_extent_3d_dict(
            format.raw(),
            &size.extent(),
            texture_usage(uses),
        );
        let raw = (device.raw().create_texture(&descriptor))
            .map_err(|thrown| WebGpuError::CreateTexture(JsException::from(thrown)))?;
        Ok(Self::adopt(raw, device, TextureOwner::Device, description))
    }

    pub(crate) fn adopt(
        raw: GpuTexture,
        device: &Arc<WebGpuDevice>,
        owner: TextureOwner,
        description: TextureDescription,
    ) -> Self {
        Self {
            raw: SendWrapper::new(raw),
            device: Arc::clone(device),
            owner,
            format: description.format,
            size: description.size,
            uses: description.uses,
        }
    }

    #[must_use]
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    #[must_use]
    pub fn size(&self) -> TextureSize {
        self.size
    }

    #[must_use]
    pub fn uses(&self) -> TextureUses {
        self.uses
    }

    pub fn view(&self) -> Result<TextureView, WebGpuError> {
        let raw = (self.raw.create_view())
            .map_err(|thrown| WebGpuError::CreateTextureView(JsException::from(thrown)))?;
        Ok(TextureView {
            raw: SendWrapper::new(raw),
            format: self.format,
        })
    }

    pub fn prepare_write<'a>(
        &'a self,
        region: TexelRegion,
        texels: &'a [u8],
    ) -> Result<TextureWrite<'a>, WebGpuError> {
        self.require(TextureUse::CopyDestination)?;
        self.require_inside(region)?;
        let TextureSize { width, height } = region.size;
        let bytes_per_row = (width.get())
            .checked_mul(self.format.bytes_per_texel())
            .ok_or(WebGpuError::TexelRowBytes {
                width,
                format: self.format,
            })?;
        let expected = u64::from(bytes_per_row) * u64::from(height.get());
        if u64::try_from(texels.len()) != Ok(expected) {
            return Err(WebGpuError::TexelBytes {
                size: region.size,
                format: self.format,
                expected,
                actual: texels.len(),
            });
        }
        let layout = GpuTexelCopyBufferLayout::new();
        layout.set_bytes_per_row(bytes_per_row);
        layout.set_rows_per_image(height.get());
        Ok(TextureWrite {
            texture: self,
            region,
            layout,
            texels,
        })
    }

    pub(crate) fn require(&self, required: TextureUse) -> Result<(), WebGpuError> {
        if self.uses.contains(required) {
            Ok(())
        } else {
            Err(WebGpuError::MissingTextureUse {
                required,
                uses: self.uses,
            })
        }
    }

    pub(crate) fn require_inside(&self, region: TexelRegion) -> Result<(), WebGpuError> {
        let fits = |origin: u32, length: NonZeroU32, limit: NonZeroU32| {
            origin
                .checked_add(length.get())
                .is_some_and(|end| end <= limit.get())
        };
        if fits(region.origin.x, region.size.width, self.size.width)
            && fits(region.origin.y, region.size.height, self.size.height)
        {
            Ok(())
        } else {
            Err(WebGpuError::TexelRegion {
                region,
                texture: self.size,
            })
        }
    }

    pub(crate) fn copy_at(&self, origin: TexelOrigin) -> GpuTexelCopyTextureInfo {
        let copy = GpuTexelCopyTextureInfo::new(&self.raw);
        let raw_origin = GpuOrigin3dDict::new();
        raw_origin.set_x(origin.x);
        raw_origin.set_y(origin.y);
        copy.set_origin_gpu_origin_3d_dict(&raw_origin);
        copy
    }
}

impl TextureWrite<'_> {
    pub fn queue(self) -> Result<(), WebGpuError> {
        let Self {
            texture,
            region,
            layout,
            texels,
        } = self;
        (texture.device.queue())
            .write_texture_with_u8_slice_and_gpu_extent_3d_dict(
                &texture.copy_at(region.origin),
                texels,
                &layout,
                &region.size.extent(),
            )
            .map_err(|thrown| WebGpuError::WriteTexture(JsException::from(thrown)))
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        match self.owner {
            TextureOwner::Device => self.raw.destroy(),
            TextureOwner::CanvasContext => {}
        }
    }
}

impl TextureView {
    #[must_use]
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    pub(crate) fn raw(&self) -> &GpuTextureView {
        &self.raw
    }
}

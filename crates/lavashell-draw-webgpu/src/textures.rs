// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, WebGpuDrawError};
use lavashell_draw::PixelRange;
use lavashell_draw_gpu::{CountedValue, TexelStaging};
use lavashell_enum_values::FlagSet;
use lavashell_webgpu::{
    TexelOrigin, TexelRegion, Texture, TextureDescription, TextureFormat, TextureSize, TextureUse,
    TextureUses, TextureView, WebGpuDevice,
};
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;

pub(crate) struct TargetTexture {
    pub(crate) texture: Texture,
    pub(crate) view: TextureView,
}

impl TargetTexture {
    pub(crate) fn new(
        device: &Arc<WebGpuDevice>,
        description: TextureDescription,
    ) -> Result<Self, WebGpuDrawError> {
        let created = WebGpuDrawError::at(BackendStep::CreateSurfaceTextures);
        let texture = Texture::new(device, description).map_err(&created)?;
        Ok(Self {
            view: texture.view().map_err(created)?,
            texture,
        })
    }

    pub(crate) fn blank(device: &Arc<WebGpuDevice>) -> Result<Self, WebGpuDrawError> {
        Self::new(
            device,
            TextureDescription {
                format: TextureFormat::Rgba8Unorm,
                size: TextureSize {
                    width: NonZeroU32::MIN,
                    height: NonZeroU32::MIN,
                },
                uses: TextureUses::new([TextureUse::Sampled]),
            },
        )
    }
}

pub(crate) fn texture_size(width: u32, height: u32) -> Option<TextureSize> {
    Some(TextureSize {
        width: NonZeroU32::new(width)?,
        height: NonZeroU32::new(height)?,
    })
}

pub(crate) fn texel_region(range: &PixelRange) -> Option<TexelRegion> {
    Some(TexelRegion {
        origin: TexelOrigin {
            x: range.columns.start,
            y: range.rows.start,
        },
        size: texture_size(
            range.columns.end.checked_sub(range.columns.start)?,
            range.rows.end.checked_sub(range.rows.start)?,
        )?,
    })
}

pub(crate) fn texel_staging(format: TextureFormat) -> Result<TexelStaging, WebGpuDrawError> {
    let out_of_range = WebGpuDrawError::range(CountedValue::BufferBytes);
    let texel_bytes = usize::try_from(format.bytes_per_texel()).map_err(&out_of_range)?;
    Ok(TexelStaging {
        texel_bytes,
        offset_alignment: NonZeroUsize::try_from(texel_bytes).map_err(out_of_range)?,
    })
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::{Texture, TextureView, WebGpuCanvasSurface, WebGpuError};
use lavashell_ids::SurfaceKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetPixels {
    Replaced,
    Kept,
    Hosted,
}

pub struct WebGpuRenderTarget {
    key: SurfaceKey,
    texture: Texture,
    view: TextureView,
    pixels: TargetPixels,
}

impl WebGpuRenderTarget {
    pub fn current_canvas_texture(
        key: SurfaceKey,
        canvas: &WebGpuCanvasSurface,
    ) -> Result<Self, WebGpuError> {
        Self::offscreen(key, canvas.current_texture()?, TargetPixels::Replaced)
    }

    pub fn offscreen(
        key: SurfaceKey,
        texture: Texture,
        pixels: TargetPixels,
    ) -> Result<Self, WebGpuError> {
        Ok(Self {
            key,
            view: texture.view()?,
            texture,
            pixels,
        })
    }

    #[must_use]
    pub const fn key(&self) -> &SurfaceKey {
        &self.key
    }

    #[must_use]
    pub const fn texture(&self) -> &Texture {
        &self.texture
    }

    #[must_use]
    pub const fn pixels(&self) -> TargetPixels {
        self.pixels
    }

    #[must_use]
    pub const fn view(&self) -> &TextureView {
        &self.view
    }
}

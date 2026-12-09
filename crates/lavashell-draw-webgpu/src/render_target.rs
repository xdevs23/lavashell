// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{DrawError, PixelExtent};
use lavashell_draw_gpu::RootStart;
use lavashell_ids::SurfaceKey;
use lavashell_webgpu::{Texture, TextureView, WebGpuCanvasSurface, WebGpuError};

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

impl TargetPixels {
    pub(crate) const fn root_start(self) -> RootStart {
        match self {
            Self::Hosted => RootStart::HostPixels,
            Self::Replaced | Self::Kept => RootStart::Planned,
        }
    }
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
    pub fn into_texture(self) -> Texture {
        self.texture
    }

    #[must_use]
    pub const fn pixels(&self) -> TargetPixels {
        self.pixels
    }

    pub(crate) const fn view(&self) -> &TextureView {
        &self.view
    }

    pub(crate) fn extent(&self) -> Result<PixelExtent, DrawError> {
        let size = self.texture.size();
        PixelExtent::new(size.width.get(), size.height.get())
    }
}

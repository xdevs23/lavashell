// SPDX-License-Identifier: GPL-3.0-only
use crate::texture::{TextureOwner, require_texture_shape, texture_usage};
use crate::{
    JsException, Texture, TextureDescription, TextureFormat, TextureSize, TextureUses,
    WebGpuDevice, WebGpuError,
};
use lavashell_enum_values::FlagSet;
use send_wrapper::SendWrapper;
use std::num::NonZeroU32;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use web_sys::{
    GpuCanvasAlphaMode, GpuCanvasConfiguration, GpuCanvasContext, GpuTextureFormat,
    HtmlCanvasElement,
};

const CONTEXT_KIND: &str = "webgpu";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasFormat {
    Bgra8Unorm,
    Rgba8Unorm,
    Rgba16Float,
}

impl CanvasFormat {
    pub(crate) fn from_raw(raw: GpuTextureFormat) -> Option<Self> {
        match raw {
            GpuTextureFormat::Bgra8unorm => Some(Self::Bgra8Unorm),
            GpuTextureFormat::Rgba8unorm => Some(Self::Rgba8Unorm),
            GpuTextureFormat::Rgba16float => Some(Self::Rgba16Float),
            _ => None,
        }
    }
}

impl From<CanvasFormat> for TextureFormat {
    fn from(format: CanvasFormat) -> Self {
        match format {
            CanvasFormat::Bgra8Unorm => Self::Bgra8Unorm,
            CanvasFormat::Rgba8Unorm => Self::Rgba8Unorm,
            CanvasFormat::Rgba16Float => Self::Rgba16Float,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasAlphaMode {
    Opaque,
    Premultiplied,
}

impl CanvasAlphaMode {
    fn raw(self) -> GpuCanvasAlphaMode {
        match self {
            Self::Opaque => GpuCanvasAlphaMode::Opaque,
            Self::Premultiplied => GpuCanvasAlphaMode::Premultiplied,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasConfiguration {
    pub format: CanvasFormat,
    pub alpha: CanvasAlphaMode,
    pub uses: TextureUses,
}

pub struct WebGpuCanvasSurface {
    canvas: SendWrapper<HtmlCanvasElement>,
    context: SendWrapper<GpuCanvasContext>,
    device: Arc<WebGpuDevice>,
    configuration: Option<CanvasConfiguration>,
}

impl WebGpuCanvasSurface {
    pub fn new(device: &Arc<WebGpuDevice>, canvas: HtmlCanvasElement) -> Result<Self, WebGpuError> {
        let context = (canvas.get_context(CONTEXT_KIND))
            .map_err(|thrown| WebGpuError::CanvasContext(JsException::from(thrown)))?
            .and_then(|context| context.dyn_into::<GpuCanvasContext>().ok())
            .ok_or(WebGpuError::CanvasContextTaken)?;
        Ok(Self {
            canvas: SendWrapper::new(canvas),
            context: SendWrapper::new(context),
            device: Arc::clone(device),
            configuration: None,
        })
    }

    #[must_use]
    pub fn backing_size(&self) -> Option<TextureSize> {
        NonZeroU32::new(self.canvas.width())
            .zip(NonZeroU32::new(self.canvas.height()))
            .map(|(width, height)| TextureSize { width, height })
    }

    pub fn configure(&mut self, configuration: CanvasConfiguration) -> Result<(), WebGpuError> {
        let CanvasConfiguration {
            format,
            alpha,
            uses,
        } = configuration;
        if uses.is_empty() {
            return Err(WebGpuError::TextureWithoutUse);
        }
        let raw = GpuCanvasConfiguration::new(self.device.raw(), TextureFormat::from(format).raw());
        raw.set_alpha_mode(alpha.raw());
        raw.set_usage(texture_usage(uses));
        (self.context.configure(&raw))
            .map_err(|thrown| WebGpuError::ConfigureCanvas(JsException::from(thrown)))?;
        self.configuration = Some(configuration);
        Ok(())
    }

    #[must_use]
    pub fn configuration(&self) -> Option<CanvasConfiguration> {
        self.configuration
    }

    pub fn current_texture(&self) -> Result<Texture, WebGpuError> {
        let configuration = self.configuration.ok_or(WebGpuError::CanvasNotConfigured)?;
        let raw = (self.context.get_current_texture())
            .map_err(|thrown| WebGpuError::CurrentCanvasTexture(JsException::from(thrown)))?;
        let size = NonZeroU32::new(raw.width())
            .zip(NonZeroU32::new(raw.height()))
            .map(|(width, height)| TextureSize { width, height })
            .ok_or(WebGpuError::EmptyCanvasTexture)?;
        require_texture_shape(size, configuration.uses, self.device.limits())?;
        Ok(Texture::adopt(
            raw,
            &self.device,
            TextureOwner::CanvasContext,
            TextureDescription {
                format: TextureFormat::from(configuration.format),
                size,
                uses: configuration.uses,
            },
        ))
    }
}

impl Drop for WebGpuCanvasSurface {
    fn drop(&mut self) {
        self.context.unconfigure();
    }
}

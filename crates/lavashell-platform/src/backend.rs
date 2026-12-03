// SPDX-License-Identifier: GPL-3.0-only
use crate::{PipelineCacheFile, SurfaceControl, SurfaceRenderer};
use lavashell_renderer::text::TextConfiguration;
use lavashell_renderer::{DamageMode, Fonts, FrameTiming, Painter};
use lavashell_store::Store;

pub trait Backend: Send + 'static {
    type Surface: Send + 'static;
    type Streams: 'static;

    fn shows_scene(&self) -> bool;
}

pub trait RendererBackend<C: SurfaceControl>: Backend {
    type Renderer: SurfaceRenderer<C, Self::Surface, Self::Streams>;
    type StartError: std::error::Error + Send + 'static;

    fn start(&self, setup: &RendererSetup) -> Result<Self::Renderer, Self::StartError>;
}

pub trait HeadlessRendererBackend: Backend + Sized {
    fn create(registered: Store) -> Option<Self>;

    fn create_surface() -> Self::Surface;
}

pub type PainterSetup = Box<dyn Fn(&mut Painter) + Send>;

pub struct RendererSetup {
    pub fonts: Fonts,
    pub text: TextConfiguration,
    pub painter: Option<PainterSetup>,
    pub frame_timing: FrameTiming,
    pub damage: DamageMode,
    pub pipeline_cache: Option<PipelineCacheFile>,
}

impl RendererSetup {
    pub fn painter(&self, registered: &Store) -> Result<Painter, lavashell_renderer::Error> {
        let mut painter = Painter::new(registered, &self.fonts, self.text)?;
        painter.time_gpu_frames(self.frame_timing);
        if let Some(configure) = &self.painter {
            configure(&mut painter);
        }
        Ok(painter)
    }
}

#[cfg(any(test, feature = "test-support"))]
mod stand_in;
#[cfg(any(test, feature = "test-support"))]
pub use stand_in::NoBackend;

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanRenderer;
use lavashell_renderer::{
    Fonts, Offscreen, Painter, RendererFailure, RendererFailureCause, RendererImplementation,
    StartedRenderer,
};

pub(crate) struct OffscreenVulkan;

impl RendererImplementation<Offscreen> for OffscreenVulkan {
    fn start(&self, _: Offscreen) -> Result<Box<dyn StartedRenderer>, RendererFailure> {
        let gpu = VulkanRenderer::headless()
            .map_err(|error| RendererFailure::Start(RendererFailureCause::of(&error)))?;
        Ok(Box::new(gpu))
    }
}

impl StartedRenderer for VulkanRenderer {
    fn painter(&self, fonts: &Fonts) -> Result<Painter, RendererFailure> {
        VulkanRenderer::painter(self, fonts)
            .map_err(|error| RendererFailure::Painter(RendererFailureCause::of(&error)))
    }
}

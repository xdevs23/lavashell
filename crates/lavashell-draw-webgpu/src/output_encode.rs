// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebGpuDrawError;
use crate::frame_passes::{DrawBindings, PassPlanner, TRANSPARENT};
use crate::pipelines::PipelineKey;
use crate::render_target::{TargetPixels, WebGpuRenderTarget};
use crate::textures::texel_region;
use lavashell_draw::{DrawError, ExecutionPlan, OutputColorSpace, OutputHeadroom, PixelRange};
use lavashell_draw_gpu::{PassClear, decode_constants, encode_constants};
use lavashell_enum_values::{FlagSet, enum_with_values};
use lavashell_webgpu::{CanvasFormat, ColorLoad, TextureFormat, TextureUse, TextureView};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum OutputTexels {
        Rgba8,
        Bgra8,
    }

    pub(crate) const ALL;
}

impl OutputTexels {
    pub(crate) const fn format(self) -> TextureFormat {
        match self {
            Self::Rgba8 => TextureFormat::Rgba8Unorm,
            Self::Bgra8 => TextureFormat::Bgra8Unorm,
        }
    }

    fn of(format: TextureFormat) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|texels| texels.format() == format)
    }

    const fn color_space(self) -> OutputColorSpace {
        match self {
            Self::Rgba8 | Self::Bgra8 => OutputColorSpace::SrgbRgba8,
        }
    }
}

pub(crate) fn surface_encoding(format: CanvasFormat) -> Option<OutputColorSpace> {
    OutputTexels::of(TextureFormat::from(format)).map(OutputTexels::color_space)
}

pub(crate) struct OutputImage {
    texels: OutputTexels,
    pixels: TargetPixels,
}

impl OutputImage {
    pub(crate) fn of(target: &WebGpuRenderTarget) -> Result<Self, WebGpuDrawError> {
        let texture = target.texture();
        let format = texture.format();
        let texels =
            OutputTexels::of(format).ok_or(WebGpuDrawError::RenderTargetFormat { format })?;
        let pixels = target.pixels();
        let decoded = (pixels == TargetPixels::Hosted).then_some(TextureUse::Sampled);
        let uses = texture.uses();
        if let Some(required) = (std::iter::once(TextureUse::RenderAttachment).chain(decoded))
            .find(|required| !uses.contains(*required))
        {
            return Err(WebGpuDrawError::RenderTargetUse { required });
        }
        Ok(Self { texels, pixels })
    }

    pub(crate) const fn headroom(&self) -> OutputHeadroom {
        self.texels.color_space().headroom()
    }

    pub(crate) fn encoded_region(&self, plan: &ExecutionPlan) -> Option<PixelRange> {
        let extent = plan.extent();
        match self.pixels {
            TargetPixels::Kept => (plan.scissor()).and_then(|damage| damage.pixel_range(extent)),
            TargetPixels::Replaced | TargetPixels::Hosted => Some(extent.pixel_range()),
        }
    }

    const fn encode_load(&self) -> ColorLoad {
        match self.pixels {
            TargetPixels::Kept => ColorLoad::Keep,
            TargetPixels::Replaced | TargetPixels::Hosted => ColorLoad::Clear(TRANSPARENT),
        }
    }

    pub(crate) fn plan_decode<'frame>(
        &self,
        planner: &mut PassPlanner<'frame>,
        target: &'frame WebGpuRenderTarget,
        into: &'frame TextureView,
        clear: &PassClear,
    ) -> Result<(), DrawError> {
        let Some(scissor) = texel_region(&clear.range) else {
            return Ok(());
        };
        let decode = planner.cover(
            PipelineKey::Decode,
            DrawBindings::single_source(target.view()),
            &decode_constants(self.texels.color_space(), clear.color)?,
            scissor,
        )?;
        planner.render(into, ColorLoad::Keep, vec![decode]);
        Ok(())
    }

    pub(crate) fn plan_encode<'frame>(
        &self,
        planner: &mut PassPlanner<'frame>,
        root: &'frame TextureView,
        target: &'frame WebGpuRenderTarget,
        region: &PixelRange,
    ) -> Result<(), DrawError> {
        let Some(scissor) = texel_region(region) else {
            return Ok(());
        };
        let encode = planner.cover(
            PipelineKey::Encode(self.texels),
            DrawBindings::single_source(root),
            &encode_constants(self.texels.color_space())?,
            scissor,
        )?;
        planner.render(target.view(), self.encode_load(), vec![encode]);
        Ok(())
    }
}

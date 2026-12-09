// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::ExternalImageId;
use lavashell_draw_gpu::{BoundExternalImages, SampledExternal, TexelExtent};
use lavashell_draw_shaders::shader_codes::ExternalFiltering;
use lavashell_vulkan::{ExternalBindings, ExternalSampling};

// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#formats-requiring-sampler-ycbcr-conversion
const CONVERTED_CROP_INSET: f32 = 1.0;
const RGBA_CROP_INSET: f32 = 0.5;

#[derive(Clone, Copy)]
pub(crate) struct SampledBindings<'frame> {
    bindings: &'frame ExternalBindings,
}

const fn crop_inset(sampling: ExternalSampling) -> f32 {
    match sampling {
        ExternalSampling::Rgba => RGBA_CROP_INSET,
        ExternalSampling::Converted(_) => CONVERTED_CROP_INSET,
    }
}

const fn filtering(sampling: ExternalSampling) -> ExternalFiltering {
    match sampling {
        ExternalSampling::Rgba => ExternalFiltering::BetweenDecodedTexels,
        ExternalSampling::Converted(_) => ExternalFiltering::InTheConversion,
    }
}

impl<'frame> SampledBindings<'frame> {
    pub(crate) const fn of(bindings: &'frame ExternalBindings) -> Self {
        Self { bindings }
    }

    pub(crate) const fn bindings(self) -> &'frame ExternalBindings {
        self.bindings
    }
}

impl BoundExternalImages for SampledBindings<'_> {
    type Sampling = ExternalSampling;

    fn sampled(&self, image: &ExternalImageId) -> Option<SampledExternal<ExternalSampling>> {
        let bound = self.bindings.get(image)?;
        let sampling = bound.sampler().sampling();
        let extent = bound.view().image().extent();
        Some(SampledExternal {
            extent: TexelExtent {
                width: extent.width,
                height: extent.height,
            },
            sampling,
            filtering: filtering(sampling),
            crop_inset: crop_inset(sampling),
        })
    }
}

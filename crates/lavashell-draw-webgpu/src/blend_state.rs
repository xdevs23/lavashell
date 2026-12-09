// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_shaders::{AddedBlend, BlendFactor, BlendRoute, DualSource, FixedBlend};
use lavashell_webgpu::{Blend, BlendEquation, BlendOp, WebGpuDevice};

pub(crate) fn dual_source_of(device: &WebGpuDevice) -> DualSource {
    if device.dual_source_blending() {
        DualSource::Supported
    } else {
        DualSource::Unsupported
    }
}

const fn webgpu_factor(factor: BlendFactor) -> lavashell_webgpu::BlendFactor {
    use lavashell_webgpu::BlendFactor as F;
    match factor {
        BlendFactor::Zero => F::Zero,
        BlendFactor::One => F::One,
        BlendFactor::OneMinusSourceColor => F::OneMinusSourceColor,
        BlendFactor::OneMinusSourceAlpha => F::OneMinusSourceAlpha,
        BlendFactor::DestinationAlpha => F::DestinationAlpha,
        BlendFactor::OneMinusDestinationAlpha => F::OneMinusDestinationAlpha,
        BlendFactor::SecondSourceColor => F::SecondSourceColor,
        BlendFactor::SecondSourceAlpha => F::SecondSourceAlpha,
    }
}

const fn webgpu_equation(added: AddedBlend) -> BlendEquation {
    BlendEquation {
        source: webgpu_factor(added.source),
        destination: webgpu_factor(added.destination),
        op: BlendOp::Add,
    }
}

pub(crate) fn pipeline_blend(route: BlendRoute) -> Option<Blend> {
    route.blend().map(|FixedBlend { color, alpha }| Blend {
        color: webgpu_equation(color),
        alpha: webgpu_equation(alpha),
    })
}

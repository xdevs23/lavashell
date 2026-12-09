// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_shaders::{AddedBlend, BlendFactor, BlendRoute, DualSource, FixedBlend};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{Blend, BlendEquation, BlendOp, Device, DeviceFeature};

pub(crate) fn dual_source_of(device: &Device) -> DualSource {
    if device
        .features()
        .contains(DeviceFeature::DualSourceBlending)
    {
        DualSource::Supported
    } else {
        DualSource::Unsupported
    }
}

const fn vulkan_factor(factor: BlendFactor) -> lavashell_vulkan::BlendFactor {
    use lavashell_vulkan::BlendFactor as F;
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

const fn vulkan_equation(added: AddedBlend) -> BlendEquation {
    BlendEquation {
        source: vulkan_factor(added.source),
        destination: vulkan_factor(added.destination),
        op: BlendOp::Add,
    }
}

pub(crate) fn pipeline_blend(route: BlendRoute) -> Option<Blend> {
    route.blend().map(|FixedBlend { color, alpha }| Blend {
        color: vulkan_equation(color),
        alpha: vulkan_equation(alpha),
    })
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::effects::BlendMode as SceneBlend;
use lavashell_draw::BlendMode;

pub(crate) const fn blend_mode(mode: SceneBlend) -> BlendMode {
    match mode {
        SceneBlend::Clear => BlendMode::Clear,
        SceneBlend::Source => BlendMode::Src,
        SceneBlend::Destination => BlendMode::Dst,
        SceneBlend::SourceOver => BlendMode::SrcOver,
        SceneBlend::DestinationOver => BlendMode::DstOver,
        SceneBlend::SourceIn => BlendMode::SrcIn,
        SceneBlend::DestinationIn => BlendMode::DstIn,
        SceneBlend::SourceOut => BlendMode::SrcOut,
        SceneBlend::DestinationOut => BlendMode::DstOut,
        SceneBlend::SourceAtop => BlendMode::SrcAtop,
        SceneBlend::DestinationAtop => BlendMode::DstAtop,
        SceneBlend::Xor => BlendMode::Xor,
        SceneBlend::Plus => BlendMode::Plus,
        SceneBlend::Modulate => BlendMode::Modulate,
        SceneBlend::Screen => BlendMode::Screen,
        SceneBlend::Overlay => BlendMode::Overlay,
        SceneBlend::Darken => BlendMode::Darken,
        SceneBlend::Lighten => BlendMode::Lighten,
        SceneBlend::ColorDodge => BlendMode::ColorDodge,
        SceneBlend::ColorBurn => BlendMode::ColorBurn,
        SceneBlend::HardLight => BlendMode::HardLight,
        SceneBlend::SoftLight => BlendMode::SoftLight,
        SceneBlend::Difference => BlendMode::Difference,
        SceneBlend::Exclusion => BlendMode::Exclusion,
        SceneBlend::Multiply => BlendMode::Multiply,
        SceneBlend::Hue => BlendMode::Hue,
        SceneBlend::Saturation => BlendMode::Saturation,
        SceneBlend::Color => BlendMode::Color,
        SceneBlend::Luminosity => BlendMode::Luminosity,
    }
}

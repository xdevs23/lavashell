// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    BlendMode, BlurEdgeMode, FillRule, GradientExtend, HuePath, ShadowInterior, SweepDirection,
};
use lavashell_enum_values::enum_with_values;
use std::fmt::Debug;

pub(crate) trait ShaderCode: Copy + Debug + 'static {
    const PREFIX: &'static str;
    const VALUES: &'static [Self];

    fn code(self) -> u32;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum ShapeKind {
        RoundedRect,
        Band,
        Path,
        Shadow,
        InsideClips,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum BrushKind {
        Solid,
        Gradient,
        Layer,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum GradientGeometry {
        Linear,
        Radial,
        Sweep,
        TwoPointConical,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum SpaceCoordinates {
        LinearRec2020,
        Srgb,
        Oklab,
        Oklch,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum LayerTint {
        Plain,
        Tinted,
    }

    const ALL;
}

impl ShaderCode for ShapeKind {
    const PREFIX: &'static str = "SHAPE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::RoundedRect => 0,
            Self::Band => 1,
            Self::Path => 2,
            Self::Shadow => 3,
            Self::InsideClips => 4,
        }
    }
}

impl ShaderCode for BrushKind {
    const PREFIX: &'static str = "BRUSH";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Solid => 0,
            Self::Gradient => 1,
            Self::Layer => 2,
        }
    }
}

impl ShaderCode for GradientGeometry {
    const PREFIX: &'static str = "GRADIENT";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Linear => 0,
            Self::Radial => 1,
            Self::Sweep => 2,
            Self::TwoPointConical => 3,
        }
    }
}

impl ShaderCode for SpaceCoordinates {
    const PREFIX: &'static str = "SPACE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::LinearRec2020 => 0,
            Self::Srgb => 1,
            Self::Oklab => 2,
            Self::Oklch => 3,
        }
    }
}

impl ShaderCode for LayerTint {
    const PREFIX: &'static str = "LAYER";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Plain => 0,
            Self::Tinted => 1,
        }
    }
}

impl ShaderCode for HuePath {
    const PREFIX: &'static str = "HUE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Shorter => 0,
            Self::Longer => 1,
            Self::Increasing => 2,
            Self::Decreasing => 3,
        }
    }
}

impl ShaderCode for GradientExtend {
    const PREFIX: &'static str = "EXTEND";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Clamp => 0,
            Self::Repeat => 1,
            Self::Mirror => 2,
            Self::Decal => 3,
        }
    }
}

impl ShaderCode for SweepDirection {
    const PREFIX: &'static str = "SWEEP";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Clockwise => 0,
            Self::Counterclockwise => 1,
        }
    }
}

impl ShaderCode for FillRule {
    const PREFIX: &'static str = "FILL";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::NonZero => 0,
            Self::EvenOdd => 1,
        }
    }
}

impl ShaderCode for ShadowInterior {
    const PREFIX: &'static str = "SHADOW";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Drawn => 0,
            Self::Cut => 1,
        }
    }
}

impl ShaderCode for BlurEdgeMode {
    const PREFIX: &'static str = "EDGE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Decal => 0,
            Self::Clamp => 1,
        }
    }
}

impl ShaderCode for BlendMode {
    const PREFIX: &'static str = "BLEND";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Clear => 0,
            Self::Src => 1,
            Self::Dst => 2,
            Self::SrcOver => 3,
            Self::DstOver => 4,
            Self::SrcIn => 5,
            Self::DstIn => 6,
            Self::SrcOut => 7,
            Self::DstOut => 8,
            Self::SrcAtop => 9,
            Self::DstAtop => 10,
            Self::Xor => 11,
            Self::Plus => 12,
            Self::Modulate => 13,
            Self::Screen => 14,
            Self::Overlay => 15,
            Self::Darken => 16,
            Self::Lighten => 17,
            Self::ColorDodge => 18,
            Self::ColorBurn => 19,
            Self::HardLight => 20,
            Self::SoftLight => 21,
            Self::Difference => 22,
            Self::Exclusion => 23,
            Self::Multiply => 24,
            Self::Hue => 25,
            Self::Saturation => 26,
            Self::Color => 27,
            Self::Luminosity => 28,
        }
    }
}

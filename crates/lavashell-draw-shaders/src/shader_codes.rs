// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    BlendMode, BlurEdgeMode, ClipSide, ExternalAlpha, FillRule, GradientExtend, GroupLayer,
    HuePath, ImageSampling, SampledTransfer, ShadowInterior, SweepDirection, TransferFunction,
};
use lavashell_enum_values::enum_with_values;
use std::fmt::Debug;

pub trait ShaderCode: Copy + Debug + 'static {
    const PREFIX: &'static str;
    const VALUES: &'static [Self];

    fn code(self) -> u32;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ShapeKind {
        Rect,
        RoundedRect,
        Band,
        Path,
        Shadow,
        InsideClips,
        Glyph,
        Field,
        Cutout,
        AxisRoundedRect,
        AxisBand,
        AxisCutout,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MaskSampling {
        SingleChannel,
        Rgba,
        Bilinear,
        AffineBilinear,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum LayerUpsample {
        None,
        Decal,
        Clamp,
        QuarterDecal,
        QuarterClamp,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldMemberKind {
        Rounded,
        Hollow,
        Contour,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldAreaKind {
        Below,
        Between,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MemberAreaKind {
        Blended,
        Outline,
        Polygon,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldNodeKind {
        Leaf,
        Split,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ClipOutlineKind {
        RoundedRect,
        Path,
        Field,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ExternalFiltering {
        BetweenDecodedTexels,
        InTheConversion,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ToneMapMode {
        None,
        Bt2390,
        ExtendedLinear,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum BrushKind {
        Solid,
        Gradient,
        Layer,
        Image,
        Program,
        Ramp,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum GradientGeometry {
        Linear,
        Radial,
        Sweep,
        TwoPointConical,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SpaceCoordinates {
        LinearRec2020,
        Srgb,
        Oklab,
        Oklch,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum GradientOutputSpace {
        LinearRec2020,
        LinearSrgb,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum LayerTint {
        Plain,
        Tinted,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum OutputChannels {
        Codes,
        Floats,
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
            Self::Glyph => 5,
            Self::Rect => 6,
            Self::Field => 7,
            Self::Cutout => 8,
            Self::AxisRoundedRect => 9,
            Self::AxisBand => 10,
            Self::AxisCutout => 11,
        }
    }
}

impl ShaderCode for FieldMemberKind {
    const PREFIX: &'static str = "FIELD_MEMBER";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Rounded => 0,
            Self::Hollow => 1,
            Self::Contour => 2,
        }
    }
}

impl ShaderCode for FieldAreaKind {
    const PREFIX: &'static str = "FIELD_AREA";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Below => 0,
            Self::Between => 1,
        }
    }
}

impl ShaderCode for MemberAreaKind {
    const PREFIX: &'static str = "MEMBER_AREA";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Blended => 0,
            Self::Outline => 1,
            Self::Polygon => 2,
        }
    }
}

impl ShaderCode for FieldNodeKind {
    const PREFIX: &'static str = "FIELD_NODE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Leaf => 0,
            Self::Split => 1,
        }
    }
}

impl ShaderCode for MaskSampling {
    const PREFIX: &'static str = "MASK";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::SingleChannel => 0,
            Self::Rgba => 1,
            Self::Bilinear => 2,
            Self::AffineBilinear => 3,
        }
    }
}

impl ShaderCode for LayerUpsample {
    const PREFIX: &'static str = "LAYER_UPSAMPLE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Decal => 1,
            Self::Clamp => 2,
            Self::QuarterDecal => 3,
            Self::QuarterClamp => 4,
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
            Self::Image => 3,
            Self::Program => 4,
            Self::Ramp => 5,
        }
    }
}

impl ShaderCode for ImageSampling {
    const PREFIX: &'static str = "SAMPLING";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Nearest => 0,
            Self::Linear => 1,
            Self::Mipmapped => 2,
        }
    }
}

impl ShaderCode for SampledTransfer {
    const PREFIX: &'static str = "SAMPLED_TRANSFER";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Srgb => 0,
            Self::Linear => 1,
            Self::Pq => 2,
            Self::Hlg => 3,
        }
    }
}

impl ShaderCode for ExternalFiltering {
    const PREFIX: &'static str = "EXTERNAL_FILTERING";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::BetweenDecodedTexels => 0,
            Self::InTheConversion => 1,
        }
    }
}

impl ShaderCode for ToneMapMode {
    const PREFIX: &'static str = "TONE_MAP";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Bt2390 => 1,
            Self::ExtendedLinear => 2,
        }
    }
}

impl ShaderCode for ExternalAlpha {
    const PREFIX: &'static str = "EXTERNAL_ALPHA";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Premultiplied => 0,
            Self::Undefined => 1,
            Self::Straight => 2,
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

impl ShaderCode for GradientOutputSpace {
    const PREFIX: &'static str = "GRADIENT_OUTPUT";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::LinearRec2020 => 0,
            Self::LinearSrgb => 1,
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

impl ShaderCode for OutputChannels {
    const PREFIX: &'static str = "CHANNELS";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Codes => 0,
            Self::Floats => 1,
        }
    }
}

impl ShaderCode for TransferFunction {
    const PREFIX: &'static str = "TRANSFER";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Srgb => 0,
            Self::Pq => 1,
            Self::ScRgb => 2,
            Self::Linear => 3,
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

impl ShaderCode for ClipOutlineKind {
    const PREFIX: &'static str = "CLIP_OUTLINE";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::RoundedRect => 0,
            Self::Path => 1,
            Self::Field => 2,
        }
    }
}

impl ShaderCode for ClipSide {
    const PREFIX: &'static str = "CLIP";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Inside => 0,
            Self::Outside => 1,
        }
    }
}

impl ShaderCode for GroupLayer {
    const PREFIX: &'static str = "GROUP";
    const VALUES: &'static [Self] = &Self::ALL;

    fn code(self) -> u32 {
        match self {
            Self::Isolated => 0,
            Self::StartsFromBelow => 1,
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

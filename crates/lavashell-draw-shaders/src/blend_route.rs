// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::BlendMode;
use lavashell_enum_values::enum_with_values;
use naga::valid::Capabilities;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum DualSource {
        Supported,
        Unsupported,
    }

    pub const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Coverage {
        Shared,
        PerChannel,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendRoute {
    Overwrite,
    SingleSource(BlendMode),
    DualSource(BlendMode),
    DestinationRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    OneMinusSourceColor,
    OneMinusSourceAlpha,
    DestinationAlpha,
    OneMinusDestinationAlpha,
    SecondSourceColor,
    SecondSourceAlpha,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddedBlend {
    pub source: BlendFactor,
    pub destination: BlendFactor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedBlend {
    pub color: AddedBlend,
    pub alpha: AddedBlend,
}

const fn added(source: BlendFactor, destination: BlendFactor) -> AddedBlend {
    AddedBlend {
        source,
        destination,
    }
}

const fn both(source: BlendFactor, destination: BlendFactor) -> FixedBlend {
    FixedBlend {
        color: added(source, destination),
        alpha: added(source, destination),
    }
}

fn single_source_blend(mode: BlendMode) -> Option<FixedBlend> {
    use BlendFactor as F;
    match mode {
        BlendMode::Dst => Some(both(F::Zero, F::One)),
        BlendMode::SrcOver => Some(both(F::One, F::OneMinusSourceAlpha)),
        BlendMode::DstOver => Some(both(F::OneMinusDestinationAlpha, F::One)),
        BlendMode::DstOut => Some(both(F::Zero, F::OneMinusSourceAlpha)),
        BlendMode::SrcAtop => Some(both(F::DestinationAlpha, F::OneMinusSourceAlpha)),
        BlendMode::Xor => Some(both(F::OneMinusDestinationAlpha, F::OneMinusSourceAlpha)),
        BlendMode::Screen => Some(FixedBlend {
            color: added(F::One, F::OneMinusSourceColor),
            alpha: added(F::One, F::OneMinusSourceAlpha),
        }),
        _ => None,
    }
}

fn dual_source_blend(mode: BlendMode) -> Option<FixedBlend> {
    use BlendFactor as F;
    let kept = |source| FixedBlend {
        color: added(source, F::SecondSourceColor),
        alpha: added(source, F::SecondSourceAlpha),
    };
    match mode {
        BlendMode::Clear | BlendMode::DstIn | BlendMode::Modulate => Some(kept(F::Zero)),
        BlendMode::Src | BlendMode::SrcOver => Some(kept(F::One)),
        BlendMode::SrcIn => Some(kept(F::DestinationAlpha)),
        BlendMode::SrcOut | BlendMode::DstAtop => Some(kept(F::OneMinusDestinationAlpha)),
        _ => None,
    }
}

impl DualSource {
    #[must_use]
    pub fn route(self, mode: BlendMode, coverage: Coverage) -> BlendRoute {
        let single_source = single_source_blend(mode).filter(|_| coverage == Coverage::Shared);
        match (single_source, dual_source_blend(mode), self) {
            (Some(_), _, _) => BlendRoute::SingleSource(mode),
            (None, Some(_), Self::Supported) => BlendRoute::DualSource(mode),
            (None, None, _) | (None, Some(_), Self::Unsupported) => BlendRoute::DestinationRead,
        }
    }

    pub(crate) const fn capabilities(self) -> Capabilities {
        match self {
            Self::Supported => Capabilities::DUAL_SOURCE_BLENDING,
            Self::Unsupported => Capabilities::empty(),
        }
    }
}

impl BlendRoute {
    #[must_use]
    pub fn blend(self) -> Option<FixedBlend> {
        match self {
            Self::Overwrite | Self::DestinationRead => None,
            Self::SingleSource(mode) => single_source_blend(mode),
            Self::DualSource(mode) => dual_source_blend(mode),
        }
    }

    #[must_use]
    pub const fn reads_destination(self) -> bool {
        matches!(self, Self::DestinationRead)
    }
}

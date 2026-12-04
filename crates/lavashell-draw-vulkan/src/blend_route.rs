// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::BlendMode;
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::enum_with_values;
use lavashell_vulkan::{Blend, BlendEquation, BlendFactor, BlendOp, Device, DeviceFeature};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum DualSourceBlending {
        Supported,
        Unsupported,
    }

    pub(crate) const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum Coverage {
        Shared,
        PerChannel,
    }

    pub(crate) const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BlendRoute {
    SingleSource(BlendMode),
    DualSource(BlendMode),
    DestinationRead,
}

const fn added(source: BlendFactor, destination: BlendFactor) -> BlendEquation {
    BlendEquation {
        source,
        destination,
        op: BlendOp::Add,
    }
}

const fn both(source: BlendFactor, destination: BlendFactor) -> Blend {
    Blend {
        color: added(source, destination),
        alpha: added(source, destination),
    }
}

fn single_source_blend(mode: BlendMode) -> Option<Blend> {
    use BlendFactor as F;
    match mode {
        BlendMode::Dst => Some(both(F::Zero, F::One)),
        BlendMode::SrcOver => Some(both(F::One, F::OneMinusSourceAlpha)),
        BlendMode::DstOver => Some(both(F::OneMinusDestinationAlpha, F::One)),
        BlendMode::DstOut => Some(both(F::Zero, F::OneMinusSourceAlpha)),
        BlendMode::SrcAtop => Some(both(F::DestinationAlpha, F::OneMinusSourceAlpha)),
        BlendMode::Xor => Some(both(F::OneMinusDestinationAlpha, F::OneMinusSourceAlpha)),
        BlendMode::Screen => Some(Blend {
            color: added(F::One, F::OneMinusSourceColor),
            alpha: added(F::One, F::OneMinusSourceAlpha),
        }),
        _ => None,
    }
}

fn dual_source_blend(mode: BlendMode) -> Option<Blend> {
    use BlendFactor as F;
    let kept = |source| Blend {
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

impl DualSourceBlending {
    pub(crate) fn of(device: &Device) -> Self {
        if device
            .features()
            .contains(DeviceFeature::DualSourceBlending)
        {
            Self::Supported
        } else {
            Self::Unsupported
        }
    }

    pub(crate) fn route(self, mode: BlendMode, coverage: Coverage) -> BlendRoute {
        let single_source = single_source_blend(mode).filter(|_| coverage == Coverage::Shared);
        match (single_source, dual_source_blend(mode), self) {
            (Some(_), _, _) => BlendRoute::SingleSource(mode),
            (None, Some(_), Self::Supported) => BlendRoute::DualSource(mode),
            (None, None, _) | (None, Some(_), Self::Unsupported) => BlendRoute::DestinationRead,
        }
    }
}

impl BlendRoute {
    pub(crate) fn blend(self) -> Option<Blend> {
        match self {
            Self::DestinationRead => None,
            Self::SingleSource(mode) => single_source_blend(mode),
            Self::DualSource(mode) => dual_source_blend(mode),
        }
    }

    pub(crate) const fn reads_destination(self) -> bool {
        matches!(self, Self::DestinationRead)
    }
}

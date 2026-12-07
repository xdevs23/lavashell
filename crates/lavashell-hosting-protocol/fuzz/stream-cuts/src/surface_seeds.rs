// SPDX-License-Identifier: GPL-3.0-only

use arbitrary::Arbitrary;
use lavashell_hosting_protocol::{
    AttachmentIndex, ColorEncoding, FixedRate, MonotonicInstant, NonZeroDuration, Primaries,
    RefreshConfig, RefreshTarget, RgbFormat, SurfaceAlpha, SurfaceColor, SurfaceFormat, SurfaceId,
    SurfacePixels, Transfer, YcbcrEncoding, YcbcrFormat, YcbcrModel, YcbcrRange,
};
use std::time::Duration;

#[derive(Arbitrary, Debug)]
pub enum FormatSeed {
    Rgb(u8),
    Ycbcr(u8),
}

#[derive(Arbitrary, Clone, Copy, Debug)]
pub struct YcbcrSeed {
    model: u8,
    range: u8,
}

#[derive(Arbitrary, Debug)]
pub enum PixelsSeed {
    Rgb { format: u8, alpha: u8 },
    Ycbcr { format: u8, encoding: YcbcrSeed },
}

#[derive(Arbitrary, Debug)]
pub enum EncodingSeed {
    Rgb { alpha: u8 },
    Ycbcr(YcbcrSeed),
}

#[derive(Arbitrary, Debug)]
pub struct ColorSeed {
    primaries: u8,
    transfer: u8,
    encoding: EncodingSeed,
}

#[derive(Arbitrary, Debug)]
pub enum RefreshSeed {
    Variable,
    Display,
    Interval(DurationSeed),
}

#[derive(Arbitrary, Clone, Copy, Debug)]
pub struct DurationSeed {
    seconds: u64,
    nanoseconds: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct NextAttachment(pub(crate) AttachmentIndex);

impl NextAttachment {
    pub(crate) const FIRST: Self = Self(AttachmentIndex(0));

    pub(crate) fn plus(self, count: usize) -> Option<AttachmentIndex> {
        (self.0.0)
            .checked_add(u64::try_from(count).ok()?)
            .map(AttachmentIndex)
    }

    pub(crate) fn after(
        self,
        sent: impl Iterator<Item = AttachmentIndex>,
    ) -> Option<NextAttachment> {
        match sent.last() {
            Some(last) => last
                .0
                .checked_add(1)
                .map(|next| Self(AttachmentIndex(next))),
            None => Some(self),
        }
    }
}

pub(crate) fn primaries(seed: u8) -> Option<Primaries> {
    Primaries::ALL.get(usize::from(seed)).copied()
}

pub(crate) fn transfer(seed: u8) -> Option<Transfer> {
    Transfer::ALL.get(usize::from(seed)).copied()
}

fn alpha(seed: u8) -> Option<SurfaceAlpha> {
    SurfaceAlpha::ALL.get(usize::from(seed)).copied()
}

fn rgb_format(seed: u8) -> Option<RgbFormat> {
    RgbFormat::ALL.get(usize::from(seed)).copied()
}

fn ycbcr_format(seed: u8) -> Option<YcbcrFormat> {
    YcbcrFormat::ALL.get(usize::from(seed)).copied()
}

impl FormatSeed {
    pub(crate) fn format(&self) -> Option<SurfaceFormat> {
        Some(match self {
            Self::Rgb(format) => SurfaceFormat::Rgb(rgb_format(*format)?),
            Self::Ycbcr(format) => SurfaceFormat::Ycbcr(ycbcr_format(*format)?),
        })
    }
}

impl YcbcrSeed {
    fn encoding(self) -> Option<YcbcrEncoding> {
        Some(YcbcrEncoding {
            model: *YcbcrModel::ALL.get(usize::from(self.model))?,
            range: *YcbcrRange::ALL.get(usize::from(self.range))?,
        })
    }
}

impl PixelsSeed {
    pub(crate) fn pixels(&self) -> Option<SurfacePixels> {
        Some(match self {
            Self::Rgb {
                format,
                alpha: seed,
            } => SurfacePixels::Rgb {
                format: rgb_format(*format)?,
                alpha: alpha(*seed)?,
            },
            Self::Ycbcr { format, encoding } => SurfacePixels::Ycbcr {
                format: ycbcr_format(*format)?,
                encoding: encoding.encoding()?,
            },
        })
    }
}

impl EncodingSeed {
    fn encoding(&self) -> Option<ColorEncoding> {
        Some(match self {
            Self::Rgb { alpha: seed } => ColorEncoding::Rgb(alpha(*seed)?),
            Self::Ycbcr(encoding) => ColorEncoding::Ycbcr(encoding.encoding()?),
        })
    }
}

impl ColorSeed {
    pub(crate) fn color(&self) -> Option<SurfaceColor> {
        Some(SurfaceColor {
            primaries: primaries(self.primaries)?,
            transfer: transfer(self.transfer)?,
            encoding: self.encoding.encoding()?,
        })
    }
}

impl RefreshSeed {
    pub(crate) fn refresh(&self) -> Option<RefreshConfig> {
        Some(match self {
            Self::Variable => RefreshConfig::Variable,
            Self::Display => RefreshConfig::Fixed(FixedRate::Display),
            Self::Interval(interval) => {
                RefreshConfig::Fixed(FixedRate::Interval(interval.non_zero()?))
            }
        })
    }
}

impl DurationSeed {
    fn duration(self) -> Option<Duration> {
        Duration::from_secs(self.seconds)
            .checked_add(Duration::from_nanos(u64::from(self.nanoseconds)))
    }

    pub(crate) fn instant(self) -> Option<MonotonicInstant> {
        self.duration().map(MonotonicInstant)
    }

    pub(crate) fn non_zero(self) -> Option<NonZeroDuration> {
        NonZeroDuration::new(self.duration()?)
    }
}

pub(crate) fn refresh_target(surface: Option<u64>) -> RefreshTarget {
    surface.map_or(RefreshTarget::Scene, |surface| {
        RefreshTarget::Surface(SurfaceId(surface))
    })
}

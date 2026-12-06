// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::units::{NumberError, Positive};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFactorReading {
    pub horizontal_pixels: f32,
    pub vertical_pixels: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFactors {
    pub(crate) horizontal_pixels: Positive,
    pub(crate) vertical_pixels: Positive,
}

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("AOSP reported the scroll factors {reading:?}, which give no wheel scroll distances")]
pub struct UnusableScrollFactors {
    pub(crate) reading: ScrollFactorReading,
    #[source]
    pub(crate) unusable: NumberError,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ScrollFactorFallback {
    #[error("{0}, so wheel scrolls keep the scroll factors reported before")]
    KeptPrevious(UnusableScrollFactors),
    #[error("{0}, so wheel scrolls stay ignored until AOSP reports usable scroll factors")]
    NoneYet(UnusableScrollFactors),
}

impl ScrollFactorReading {
    pub(crate) fn scroll_factors(self) -> Result<ScrollFactors, UnusableScrollFactors> {
        let pixels = |factor: f32| {
            Positive::try_new(f64::from(factor)).map_err(|unusable| UnusableScrollFactors {
                reading: self,
                unusable,
            })
        };
        Ok(ScrollFactors {
            horizontal_pixels: pixels(self.horizontal_pixels)?,
            vertical_pixels: pixels(self.vertical_pixels)?,
        })
    }
}

impl ScrollFactors {
    pub(crate) fn updated(
        kept: Option<Self>,
        reported: Result<Self, UnusableScrollFactors>,
    ) -> Option<Self> {
        let fallback = match (reported, kept) {
            (Ok(reported), _) => return Some(reported),
            (Err(unusable), Some(_)) => ScrollFactorFallback::KeptPrevious(unusable),
            (Err(unusable), None) => ScrollFactorFallback::NoneYet(unusable),
        };
        log::warn!("{fallback}");
        kept
    }
}

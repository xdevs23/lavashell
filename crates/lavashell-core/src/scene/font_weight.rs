// SPDX-License-Identifier: GPL-3.0-only
use crate::units::{Finite, NumberError};
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontWeight(Finite);

impl FontWeight {
    // https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-weight-numeric-values
    pub const THIN: Self = crate::constant!(Self::try_new(100.0));
    pub const EXTRA_LIGHT: Self = crate::constant!(Self::try_new(200.0));
    pub const LIGHT: Self = crate::constant!(Self::try_new(300.0));
    pub const NORMAL: Self = crate::constant!(Self::try_new(400.0));
    pub const MEDIUM: Self = crate::constant!(Self::try_new(500.0));
    pub const SEMI_BOLD: Self = crate::constant!(Self::try_new(600.0));
    pub const BOLD: Self = crate::constant!(Self::try_new(700.0));
    pub const EXTRA_BOLD: Self = crate::constant!(Self::try_new(800.0));
    pub const BLACK: Self = crate::constant!(Self::try_new(900.0));

    pub const NAMED: [Self; 9] = [
        Self::THIN,
        Self::EXTRA_LIGHT,
        Self::LIGHT,
        Self::NORMAL,
        Self::MEDIUM,
        Self::SEMI_BOLD,
        Self::BOLD,
        Self::EXTRA_BOLD,
        Self::BLACK,
    ];

    // https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-weight-numeric-values
    const LIGHTEST: Finite = crate::constant!(Finite::try_new(1.0));
    const HEAVIEST: Finite = crate::constant!(Finite::try_new(1000.0));

    pub const fn try_new(weight: f64) -> Result<Self, NumberError> {
        match Finite::try_new(weight) {
            Err(error) => Err(error),
            Ok(finite) if weight >= Self::LIGHTEST.get() && weight <= Self::HEAVIEST.get() => {
                Ok(Self(finite))
            }
            Ok(_) => Err(NumberError::OutOfRange),
        }
    }

    pub const fn saturating(weight: f64) -> Result<Self, NumberError> {
        match Finite::try_new(weight) {
            Ok(finite) => Ok(Self::clamped(finite)),
            Err(error) => Err(error),
        }
    }

    #[must_use]
    pub fn saturating_whole(weight: i32) -> Self {
        Self::clamped(Finite::from(weight))
    }

    #[must_use]
    pub const fn clamped(weight: Finite) -> Self {
        Self(weight.clamp(Self::LIGHTEST, Self::HEAVIEST))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0.get()
    }
}

impl From<FontWeight> for Finite {
    fn from(weight: FontWeight) -> Self {
        weight.0
    }
}

impl Eq for FontWeight {}

impl Ord for FontWeight {
    fn cmp(&self, other: &Self) -> Ordering {
        self.get().total_cmp(&other.get())
    }
}

impl PartialOrd for FontWeight {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Hash for FontWeight {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.get().to_bits().hash(state);
    }
}

#[cfg(feature = "serde")]
crate::encoding::checked_serde!(FontWeight(f64));

#[cfg(test)]
mod tests {
    use super::*;

    fn weight(number: f64) -> Result<FontWeight, NumberError> {
        Finite::try_new(number).map(FontWeight)
    }

    #[test]
    fn a_weight_lies_between_1_and_1000() {
        assert_eq!(FontWeight::try_new(1.0), weight(1.0));
        assert_eq!(FontWeight::try_new(1000.0), weight(1000.0));
        assert_eq!(FontWeight::try_new(0.5), Err(NumberError::OutOfRange));
        assert_eq!(FontWeight::try_new(1000.5), Err(NumberError::OutOfRange));
        assert_eq!(FontWeight::try_new(f64::NAN), Err(NumberError::NotFinite));
    }

    #[test]
    fn a_saturated_weight_stops_at_the_nearest_end_and_fails_only_when_not_finite() {
        assert_eq!(FontWeight::saturating(0.5), weight(1.0));
        assert_eq!(FontWeight::saturating(550.0), weight(550.0));
        assert_eq!(FontWeight::saturating(1040.0), weight(1000.0));
        assert_eq!(
            FontWeight::saturating(f64::INFINITY),
            Err(NumberError::NotFinite)
        );
    }

    #[test]
    fn a_whole_weight_stops_at_the_nearest_end() {
        assert_eq!(Ok(FontWeight::saturating_whole(0)), weight(1.0));
        assert_eq!(Ok(FontWeight::saturating_whole(550)), weight(550.0));
        assert_eq!(Ok(FontWeight::saturating_whole(i32::MAX)), weight(1000.0));
    }

    #[test]
    fn weights_order_from_lightest_to_heaviest() {
        let mut weights = [FontWeight::BOLD, FontWeight::THIN, FontWeight::NORMAL];
        weights.sort_unstable();
        assert_eq!(
            weights,
            [FontWeight::THIN, FontWeight::NORMAL, FontWeight::BOLD]
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::units::Finite;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reach {
    pub low: Finite,
    pub high: Finite,
}

impl Reach {
    pub(crate) const fn between(one: Finite, other: Finite) -> Self {
        Self {
            low: one.min(other),
            high: one.max(other),
        }
    }

    pub(crate) const fn at(value: Finite) -> Self {
        Self::between(value, value)
    }

    pub(crate) fn around(center: Finite, radius: Finite) -> Self {
        Self::between(center - radius, center + radius)
    }

    #[must_use]
    pub(crate) fn hull(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    #[must_use]
    pub(crate) fn plus(self, other: Self) -> Self {
        Self {
            low: self.low + other.low,
            high: self.high + other.high,
        }
    }

    #[must_use]
    pub(crate) fn times(self, factor: Finite) -> Self {
        Self::between(self.low * factor, self.high * factor)
    }
}

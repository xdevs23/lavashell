// SPDX-License-Identifier: GPL-3.0-only
use std::ops::{Div, Neg};

#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct DpPerSecond(f64);

impl DpPerSecond {
    pub const ZERO: Self = Self(0.0);

    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    #[must_use]
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    #[must_use]
    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }
}

impl Div<f64> for DpPerSecond {
    type Output = Self;

    fn div(self, divisor: f64) -> Self {
        Self(self.0 / divisor)
    }
}

impl Neg for DpPerSecond {
    type Output = Self;

    fn neg(self) -> Self {
        Self(-self.0)
    }
}

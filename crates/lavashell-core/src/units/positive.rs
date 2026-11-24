// SPDX-License-Identifier: GPL-3.0-only
use super::{Dp, Finite, NonNegative, NumberError};
use std::ops::Add;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Positive(Finite);

impl Positive {
    pub const ONE: Self = Self(Finite::ONE);

    pub const fn try_new(value: f64) -> Result<Self, NumberError> {
        match Finite::try_new(value) {
            Ok(_) if value < 0.0 => Err(NumberError::Negative),
            Ok(_) if value == 0.0 => Err(NumberError::OutOfRange),
            Ok(number) => Ok(Self(number)),
            Err(error) => Err(error),
        }
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0.get()
    }
}

impl TryFrom<Duration> for Positive {
    type Error = NumberError;

    fn try_from(duration: Duration) -> Result<Self, NumberError> {
        Self::try_new(duration.as_secs_f64())
    }
}

impl From<Positive> for Finite {
    fn from(positive: Positive) -> Self {
        positive.0
    }
}

impl Add<NonNegative> for Positive {
    type Output = Self;

    fn add(self, addend: NonNegative) -> Self {
        Self(self.0 + Finite::from(addend))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct PositiveDp(Positive);

impl PositiveDp {
    pub const fn try_new(value: Dp) -> Result<Self, NumberError> {
        match Positive::try_new(value.get()) {
            Ok(positive) => Ok(Self(positive)),
            Err(error) => Err(error),
        }
    }

    #[must_use]
    pub const fn get(self) -> Dp {
        Dp::new(self.0.get())
    }
}

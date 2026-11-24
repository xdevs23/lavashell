// SPDX-License-Identifier: GPL-3.0-only
use super::{Dp, Finite};
use std::num::TryFromIntError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NumberError {
    #[error("the number must not be negative")]
    Negative,
    #[error("the number must be finite")]
    NotFinite,
    #[error("the number is outside the range of its type")]
    OutOfRange,
    #[error("the number must be whole")]
    NotWhole,
    #[error("the count is too large to convert exactly")]
    Count(#[source] TryFromIntError),
}

const fn checked_non_negative(number: f64) -> Result<f64, NumberError> {
    if !number.is_finite() {
        Err(NumberError::NotFinite)
    } else if number < 0.0 {
        Err(NumberError::Negative)
    } else {
        Ok(number)
    }
}

const fn checked_finite(number: f64) -> Result<f64, NumberError> {
    if number.is_finite() {
        Ok(number)
    } else {
        Err(NumberError::NotFinite)
    }
}

const fn checked_fraction(number: f64) -> Result<f64, NumberError> {
    if !number.is_finite() {
        Err(NumberError::NotFinite)
    } else if number < 0.0 || number > 1.0 {
        Err(NumberError::OutOfRange)
    } else {
        Ok(number)
    }
}

const fn plain(number: f64) -> f64 {
    number
}

macro_rules! checked {
    ($name:ident($value:ty), $check:path, $number:path, $from_number:path) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
        pub struct $name(f64);
        impl $name {
            pub const ZERO: Self = Self(0.0);
            pub const fn try_new(value: $value) -> Result<Self, NumberError> {
                match $check($number(value)) {
                    Ok(number) => Ok(Self(number)),
                    Err(error) => Err(error),
                }
            }
            pub const fn get(self) -> $value {
                $from_number(self.0)
            }
        }
        impl From<$name> for $value {
            fn from(checked: $name) -> Self {
                checked.get()
            }
        }
        impl From<$name> for Finite {
            fn from(checked: $name) -> Self {
                Finite(checked.0)
            }
        }
    };
}

macro_rules! saturating {
    ($($name:ident($value:ty, $number:path)),*) => {$(
        impl $name {
            #[must_use]
            pub const fn clamped(number: Finite) -> Self {
                Self(number.0.max(0.0))
            }
            pub const fn saturating(value: $value) -> Result<Self, NumberError> {
                match Finite::try_new($number(value)) {
                    Ok(number) => Ok(Self::clamped(number)),
                    Err(error) => Err(error),
                }
            }
        }
    )*};
}

checked!(NonNegative(f64), checked_non_negative, plain, plain);

checked!(NonNegativeDp(Dp), checked_non_negative, Dp::get, Dp::new);

checked!(Fraction(f64), checked_fraction, plain, plain);

checked!(FiniteDp(Dp), checked_finite, Dp::get, Dp::new);

saturating!(NonNegative(f64, plain), NonNegativeDp(Dp, Dp::get));

impl NonNegativeDp {
    #[must_use]
    pub fn halved(self, times: u8) -> Self {
        Self(self.0 * 0.5_f64.powi(i32::from(times)))
    }

    #[must_use]
    pub fn round(self) -> Self {
        Self(self.0.round())
    }

    #[must_use]
    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }
}

impl FiniteDp {
    #[must_use]
    pub fn round(self) -> Self {
        Self(self.0.round())
    }
}

impl From<Finite> for FiniteDp {
    fn from(length: Finite) -> Self {
        Self(length.0)
    }
}

impl Fraction {
    #[must_use]
    pub const fn clamped(number: Finite) -> Self {
        Self(number.0.clamp(0.0, 1.0))
    }

    pub fn saturating(value: f64) -> Result<Self, NumberError> {
        Self::try_new(value.clamp(0.0, 1.0))
    }
}

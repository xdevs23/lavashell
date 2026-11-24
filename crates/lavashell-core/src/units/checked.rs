// SPDX-License-Identifier: GPL-3.0-only
use super::{Dp, Finite, Positive};
use std::num::TryFromIntError;
use std::ops::Mul;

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

const fn checked_non_negative(number: Finite) -> Result<Finite, NumberError> {
    if number.get() < 0.0 {
        Err(NumberError::Negative)
    } else {
        Ok(number)
    }
}

const fn checked_fraction(number: Finite) -> Result<Finite, NumberError> {
    if number.get() < 0.0 || number.get() > 1.0 {
        Err(NumberError::OutOfRange)
    } else {
        Ok(number)
    }
}

const fn plain(number: f64) -> f64 {
    number
}

macro_rules! checked {
    ($name:ident($value:ty), $number:path, $from_number:path $(, $check:path)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
        pub struct $name(Finite);
        impl $name {
            pub const ZERO: Self = Self(Finite::ZERO);
            pub const fn try_new(value: $value) -> Result<Self, NumberError> {
                let number = match Finite::try_new($number(value)) {
                    Ok(number) => number,
                    Err(error) => return Err(error),
                };
                $(let number = match $check(number) {
                    Ok(number) => number,
                    Err(error) => return Err(error),
                };)?
                Ok(Self(number))
            }
            pub const fn get(self) -> $value {
                $from_number(self.0.get())
            }
        }
        impl From<$name> for $value {
            fn from(checked: $name) -> Self {
                checked.get()
            }
        }
        impl From<$name> for Finite {
            fn from(checked: $name) -> Self {
                checked.0
            }
        }
    };
}

macro_rules! saturating {
    ($($name:ident($value:ty, $number:path)),*) => {$(
        impl $name {
            #[must_use]
            pub const fn clamped(number: Finite) -> Self {
                Self(number.max(Finite::ZERO))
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

checked!(NonNegative(f64), plain, plain, checked_non_negative);

checked!(NonNegativeDp(Dp), Dp::get, Dp::new, checked_non_negative);

checked!(Fraction(f64), plain, plain, checked_fraction);

checked!(FiniteDp(Dp), Dp::get, Dp::new);

saturating!(NonNegative(f64, plain), NonNegativeDp(Dp, Dp::get));

impl NonNegative {
    #[must_use]
    pub fn positive(self) -> Option<Positive> {
        Positive::try_new(self.get()).ok()
    }
}

impl Mul for NonNegative {
    type Output = Self;

    fn mul(self, factor: Self) -> Self {
        Self(self.0 * factor.0)
    }
}

impl NonNegativeDp {
    #[must_use]
    pub fn halved(self, times: u8) -> Self {
        Self(self.0 * crate::constant!(Finite::try_new(0.5)).powi(i32::from(times)))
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
        Self(length)
    }
}

impl Fraction {
    #[must_use]
    pub const fn clamped(number: Finite) -> Self {
        Self(number.clamp(Finite::ZERO, Finite::ONE))
    }

    pub fn saturating(value: f64) -> Result<Self, NumberError> {
        Finite::try_new(value).map(Self::clamped)
    }
}

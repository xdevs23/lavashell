// SPDX-License-Identifier: GPL-3.0-only
use super::NumberError;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Finite(pub(super) f64);

impl Finite {
    pub const ZERO: Self = Self(0.0);
    pub const ONE: Self = Self(1.0);

    pub const fn try_new(number: f64) -> Result<Self, NumberError> {
        if number.is_finite() {
            Ok(Self(number))
        } else {
            Err(NumberError::NotFinite)
        }
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    const fn saturated(not_nan: f64) -> Self {
        Self(not_nan.clamp(-f64::MAX, f64::MAX))
    }

    #[must_use]
    pub const fn clamp(self, min: Self, max: Self) -> Self {
        Self(self.0.clamp(min.0, max.0))
    }

    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    #[must_use]
    pub const fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    #[must_use]
    pub const fn midpoint(self, other: Self) -> Self {
        Self(f64::midpoint(self.0, other.0))
    }

    #[must_use]
    pub const fn power_of_two_floor(self) -> Self {
        Self(f64::from_bits(
            self.0.to_bits() & f64::NEG_INFINITY.to_bits(),
        ))
    }

    #[must_use]
    pub fn exp(self) -> Self {
        Self::saturated(self.0.exp())
    }

    #[must_use]
    pub fn exp_m1(self) -> Self {
        Self::saturated(self.0.exp_m1())
    }

    #[must_use]
    pub fn powi(self, exponent: i32) -> Self {
        Self::saturated(self.0.powi(exponent))
    }

    #[must_use]
    pub fn sqrt(self) -> Self {
        Self(self.0.max(0.0).sqrt())
    }

    #[must_use]
    pub fn sin_cos(self) -> (Self, Self) {
        let (sin, cos) = self.0.sin_cos();
        (Self(sin), Self(cos))
    }
}

macro_rules! saturating {
    ($($op:ident $method:ident),*) => {$(
        impl $op for Finite {
            type Output = Self;
            fn $method(self, rhs: Self) -> Self {
                Self::saturated(self.0.$method(rhs.0))
            }
        }
        impl $op<i32> for Finite {
            type Output = Self;
            fn $method(self, rhs: i32) -> Self {
                Self::saturated(self.0.$method(f64::from(rhs)))
            }
        }
        impl $op<Finite> for i32 {
            type Output = Finite;
            fn $method(self, rhs: Finite) -> Finite {
                Finite::saturated(f64::from(self).$method(rhs.0))
            }
        }
    )*};
}

saturating!(Add add, Sub sub, Mul mul);

impl Div for Finite {
    type Output = Self;

    fn div(self, divisor: Self) -> Self {
        let away_from_zero = divisor.0.abs().max(f64::from_bits(1)).copysign(divisor.0);
        Self::saturated(self.0 / away_from_zero)
    }
}

impl Neg for Finite {
    type Output = Self;

    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl From<i32> for Finite {
    fn from(whole: i32) -> Self {
        Self(f64::from(whole))
    }
}

impl From<Duration> for Finite {
    fn from(duration: Duration) -> Self {
        Self(duration.as_secs_f64())
    }
}

impl From<Finite> for f64 {
    fn from(finite: Finite) -> Self {
        finite.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::float_asserts::assert_f64_eq;
    use crate::test_error::TestResult;

    #[test]
    fn arithmetic_beyond_the_range_saturates() -> TestResult {
        let largest = Finite::try_new(f64::MAX)?;
        assert_f64_eq((largest + largest).get(), f64::MAX);
        assert_f64_eq((-largest - largest).get(), -f64::MAX);
        assert_f64_eq((largest * -2).get(), -f64::MAX);
        assert_f64_eq(Finite::from(1000).exp().get(), f64::MAX);
        Ok(())
    }

    #[test]
    fn a_division_by_zero_saturates_and_zero_by_zero_is_zero() -> TestResult {
        let three = Finite::from(3);
        assert_f64_eq((three / Finite::ZERO).get(), f64::MAX);
        assert_f64_eq((-three / Finite::ZERO).get(), -f64::MAX);
        assert_f64_eq((Finite::ZERO / Finite::ZERO).get(), 0.0);
        assert_f64_eq((three / Finite::try_new(1e-320)?).get(), f64::MAX);
        Ok(())
    }

    #[test]
    fn only_finite_numbers_are_finite() {
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Finite::try_new(number), Err(NumberError::NotFinite));
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use std::f64::consts;
use std::fmt;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(transparent)]
pub struct Radians(f64);

impl Radians {
    pub const ZERO: Self = Self(0.0);
    pub const FRAC_PI_4: Self = Self(consts::FRAC_PI_4);
    pub const FRAC_PI_2: Self = Self(consts::FRAC_PI_2);
    pub const PI: Self = Self(consts::PI);
    pub const TAU: Self = Self(consts::TAU);

    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn from_degrees(degrees: f64) -> Self {
        Self(degrees.to_radians())
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    #[must_use]
    pub const fn to_degrees(self) -> f64 {
        self.0.to_degrees()
    }

    #[must_use]
    pub fn sin_cos(self) -> (f64, f64) {
        self.0.sin_cos()
    }

    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    #[must_use]
    pub const fn is_finite(self) -> bool {
        self.0.is_finite()
    }

    #[must_use]
    pub fn is_full_turn(self) -> bool {
        if !self.0.is_finite() {
            return false;
        }
        let remainder = self.0.rem_euclid(consts::TAU);
        let distance = remainder.min(consts::TAU - remainder);
        distance <= self.0.abs().max(1.0) * f64::EPSILON
    }
}

pub trait RadiansExt {
    fn rad(self) -> Radians;
    fn deg(self) -> Radians;
}

impl RadiansExt for i32 {
    fn rad(self) -> Radians {
        Radians::new(f64::from(self))
    }

    fn deg(self) -> Radians {
        Radians::from_degrees(f64::from(self))
    }
}

impl RadiansExt for f64 {
    fn rad(self) -> Radians {
        Radians::new(self)
    }

    fn deg(self) -> Radians {
        Radians::from_degrees(self)
    }
}

impl fmt::Display for Radians {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} rad", self.0)
    }
}

impl Add for Radians {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Radians {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl AddAssign for Radians {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl SubAssign for Radians {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Radians {
    type Output = Self;

    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Mul<f64> for Radians {
    type Output = Self;

    fn mul(self, factor: f64) -> Self {
        Self(self.0 * factor)
    }
}

impl Mul<Radians> for f64 {
    type Output = Radians;

    fn mul(self, angle: Radians) -> Radians {
        angle * self
    }
}

impl MulAssign<f64> for Radians {
    fn mul_assign(&mut self, factor: f64) {
        *self = *self * factor;
    }
}

impl Div<f64> for Radians {
    type Output = Self;

    fn div(self, divisor: f64) -> Self {
        Self(self.0 / divisor)
    }
}

impl Div for Radians {
    type Output = f64;

    fn div(self, rhs: Self) -> f64 {
        self.0 / rhs.0
    }
}

impl DivAssign<f64> for Radians {
    fn div_assign(&mut self, divisor: f64) {
        *self = *self / divisor;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Animatable;
    use crate::float_asserts::assert_f64_eq;
    use crate::test_error::TestResult;
    use crate::units::Dp;

    #[test]
    fn radians_convert_degrees_do_arithmetic_and_format() {
        let quarter = 90.deg();
        assert_f64_eq(quarter.get(), Radians::FRAC_PI_2.get());
        assert_f64_eq(quarter.to_degrees(), 90.0);
        let mut angle = quarter + 45.deg();
        angle -= 45.deg();
        angle *= 2.0;
        angle /= 2.0;
        assert_f64_eq(angle.get(), Radians::FRAC_PI_2.get());
        assert_f64_eq((2.0 * quarter).get(), Radians::PI.get());
        assert_f64_eq((-quarter).get(), -Radians::FRAC_PI_2.get());
        assert_f64_eq(Radians::PI / Radians::FRAC_PI_2, 2.0);
        assert_eq!(format!("{}", 1.5.rad()), "1.5 rad");
    }

    #[test]
    fn full_turn_detects_zero_and_tau_multiples_and_rejects_partial_or_non_finite() {
        for identity in [
            Radians::ZERO,
            Radians::TAU,
            -Radians::TAU,
            Radians::TAU * 2.0,
            Radians::TAU * 3.0,
            360.deg(),
            720.deg(),
        ] {
            assert!(identity.is_full_turn(), "{identity:?} should be full turn");
        }
        for turned in [
            1e-9.rad(),
            Radians::FRAC_PI_2,
            Radians::PI,
            Radians::new(f64::NAN),
            Radians::new(f64::INFINITY),
            Radians::new(f64::NEG_INFINITY),
        ] {
            assert!(!turned.is_full_turn(), "{turned:?} should not be full turn");
        }
    }

    #[test]
    fn radians_animate_through_their_scalar_value() -> TestResult {
        let angle = 90.deg();
        let vector = angle.vector()?;
        assert_eq!(Radians::ZERO.at(vector), angle);
        assert!(Radians::visible_step(Dp::new(1.0)) > 0.0);
        assert!(Radians::new(f64::NAN).vector().is_err());
        Ok(())
    }

    #[cfg(feature = "serde")]
    #[test]
    fn radians_round_trip_through_serde() -> TestResult {
        let angle = 135.deg();
        let bytes = postcard::to_allocvec(&angle)?;
        assert_eq!(postcard::from_bytes::<Radians>(&bytes)?, angle);
        Ok(())
    }
}

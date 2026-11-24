// SPDX-License-Identifier: GPL-3.0-only
use super::{Animatable, Composite, VectorSpace};
use crate::geometry::FinitePoint;
use crate::output::finest_step;
use crate::scene::FontWeight;
use crate::units::{
    Dp, Finite, FiniteDp, Fraction, NonNegative, NonNegativeDp, NumberError, ScaleFactor,
};

impl VectorSpace for Finite {
    fn zero() -> Self {
        Self::ZERO
    }

    fn add(&self, rhs: &Self) -> Self {
        *self + *rhs
    }

    fn sub(&self, rhs: &Self) -> Self {
        *self - *rhs
    }

    fn scale(&self, factor: Finite) -> Self {
        *self * factor
    }

    fn max_abs(&self) -> Finite {
        self.abs()
    }
}

macro_rules! finite_value {
    ($ty:ty, $step:ty, $from_vector:path) => {
        impl Animatable for $ty {
            type Vector = Finite;
            fn vector(&self) -> Result<Finite, NumberError> {
                Ok(Finite::from(*self))
            }
            fn visible_step(pixel: Dp) -> f64 {
                <$step as Animatable>::visible_step(pixel)
            }
            fn at(&self, vector: Finite) -> Self {
                $from_vector(vector)
            }
        }
    };
}

finite_value!(FiniteDp, Dp, FiniteDp::from);

finite_value!(NonNegativeDp, Dp, NonNegativeDp::clamped);

finite_value!(NonNegative, f64, NonNegative::clamped);

finite_value!(Fraction, f64, Fraction::clamped);

finite_value!(FontWeight, f64, FontWeight::clamped);

impl Composite for FinitePoint {
    type Parts = [FiniteDp; 2];

    fn parts(&self) -> [FiniteDp; 2] {
        [self.x, self.y]
    }

    fn with_parts(&self, [x, y]: [FiniteDp; 2]) -> Self {
        Self { x, y }
    }
}

impl Animatable for ScaleFactor {
    type Vector = Finite;

    fn vector(&self) -> Result<Finite, NumberError> {
        Finite::try_new(self.get().ln())
    }

    fn visible_step(pixel: Dp) -> f64 {
        f64::visible_step(pixel)
    }

    fn at(&self, log: Finite) -> Self {
        Self::from_log(log)
    }
}

impl Animatable for Finite {
    type Vector = Finite;

    fn vector(&self) -> Result<Finite, NumberError> {
        Ok(*self)
    }

    fn visible_step(_pixel: Dp) -> f64 {
        finest_step()
    }

    fn at(&self, vector: Finite) -> Self {
        vector
    }
}

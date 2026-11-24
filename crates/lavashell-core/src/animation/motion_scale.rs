// SPDX-License-Identifier: GPL-3.0-only
use super::VectorSpace;
use crate::units::{Finite, Positive};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MotionScale {
    unit: Positive,
}

impl MotionScale {
    pub(super) fn of<V: VectorSpace>(vectors: &[&V]) -> Self {
        let largest = vectors.iter().fold(Finite::ZERO, |a, v| a.max(v.max_abs()));
        Self {
            unit: power_of_two_floor(largest),
        }
    }

    pub(super) fn reduced<V: VectorSpace>(self, vector: &V) -> V {
        vector.scale(Finite::ONE / self.unit)
    }

    pub(super) fn restored<V: VectorSpace>(self, vector: &V) -> V {
        vector.scale(Finite::from(self.unit))
    }

    pub(super) fn sampled<V: VectorSpace, const N: usize>(
        vectors: [&V; N],
        motion: impl FnOnce([&V; N]) -> (V, V),
    ) -> (V, V) {
        let scale = Self::of(&vectors);
        let reduced = vectors.map(|vector| scale.reduced(vector));
        let (position, velocity) = motion(reduced.each_ref());
        (scale.restored(&position), scale.restored(&velocity))
    }
}

fn power_of_two_floor(largest: Finite) -> Positive {
    let floor = f64::from_bits(largest.get().to_bits() & f64::INFINITY.to_bits());
    match Positive::try_new(floor) {
        Ok(floor) => floor,
        Err(_zero_below_the_normal_range) => Positive::ONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{Vector, VectorSpace};
    use crate::float_asserts::assert_f64s_eq;
    use crate::test_error::TestResult;

    #[test]
    fn the_largest_component_is_brought_between_one_and_two() -> TestResult {
        for largest in [3.0, 0.75, f64::MAX, f64::MIN_POSITIVE, 1.0] {
            let [vector, half] = [[largest], [-largest / 2.0]].map(Vector::try_new);
            let (vector, half) = (vector?, half?);
            let scale = MotionScale::of(&[&vector, &half]);
            let reduced = scale.reduced(&vector);
            let [component] = reduced.get();
            assert!(
                (1.0..2.0).contains(&component),
                "{largest} became {component}"
            );
            assert_eq!(scale.restored(&reduced), vector);
        }
        let still = Vector::<1>::zero();
        assert_eq!(MotionScale::of(&[&still]).reduced(&still), still);
        Ok(())
    }

    #[test]
    fn a_restored_component_beyond_the_range_saturates() -> TestResult {
        let scale = MotionScale::of(&[&Vector::try_new([f64::MAX])?]);
        let restored = scale.restored(&Vector::try_new([4.0, -4.0, 1.0])?);
        assert_f64s_eq(&restored.get(), &[f64::MAX, -f64::MAX, 2.0_f64.powi(1023)]);
        Ok(())
    }
}

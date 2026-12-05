// SPDX-License-Identifier: GPL-3.0-only
use crate::units::{Dp, PositiveDp};

const STRETCH_RESISTANCE: f64 = 0.55;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stretch {
    limit: PositiveDp,
}

impl Stretch {
    pub fn within(viewport: Dp) -> Option<Self> {
        PositiveDp::try_new(viewport)
            .ok()
            .map(|limit| Self { limit })
    }

    pub fn limit(self) -> Dp {
        self.limit.get()
    }

    pub fn shown(self, pulled: Dp) -> Dp {
        let (along, limit) = (pulled.abs(), self.limit());
        let shown =
            along * STRETCH_RESISTANCE * limit.get() / (along * STRETCH_RESISTANCE + limit).get();
        shown * sign_of(pulled)
    }

    pub fn pulled(self, shown: Dp) -> Dp {
        let (stretched, limit) = (shown.abs(), self.limit());
        let pulled = if stretched < limit {
            stretched * limit.get() / ((limit - stretched) * STRETCH_RESISTANCE).get()
        } else {
            stretched / STRETCH_RESISTANCE
        };
        pulled * sign_of(shown)
    }
}

fn sign_of(length: Dp) -> f64 {
    if length < Dp::ZERO { -1.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::float_asserts::assert_f64_within;
    use crate::test_error::{TestError, TestResult};
    use crate::units::DpExt;

    const DIVISION_ROUNDING: f64 = 1e-9;

    fn stretch() -> Result<Stretch, TestError> {
        Stretch::within(200.dp()).ok_or(TestError::Absent("a stretch within a viewport"))
    }

    #[test]
    fn a_pull_past_the_edge_shows_less_the_further_it_goes_and_never_the_limit() -> TestResult {
        let stretch = stretch()?;
        let shown = [1.dp(), 100.dp(), 1000.dp(), 1e9.dp()].map(|pulled| stretch.shown(pulled));
        assert_f64_within(shown[0].get(), 0.55, 0.01);
        assert!(shown.windows(2).all(|pair| pair[1] > pair[0]));
        assert!(shown.iter().all(|shown| *shown < 200.dp()));
        assert_eq!(stretch.shown(-100.dp()), -shown[1]);
        Ok(())
    }

    #[test]
    fn the_pull_behind_a_shown_stretch_shows_it_again() -> TestResult {
        let stretch = stretch()?;
        for pulled in [-300.dp(), -5.dp(), Dp::ZERO, 40.dp(), 900.dp()] {
            let again = stretch.shown(stretch.pulled(stretch.shown(pulled)));
            assert_f64_within(again.get(), stretch.shown(pulled).get(), DIVISION_ROUNDING);
        }
        Ok(())
    }

    #[test]
    fn a_stretch_shown_beyond_its_limit_is_pulled_again_from_below_its_limit() -> TestResult {
        let stretch = stretch()?;
        let again = stretch.shown(stretch.pulled(250.dp()));
        assert!(again < 200.dp() && again > Dp::ZERO);
        Ok(())
    }

    #[test]
    fn an_empty_viewport_does_not_stretch() {
        assert_eq!(Stretch::within(Dp::ZERO), None);
    }
}

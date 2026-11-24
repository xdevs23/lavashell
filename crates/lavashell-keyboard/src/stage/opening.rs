// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::{Animatable, Dp, Trajectory, Vector, VectorSpace};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Opening {
    share: f64,
    panel: Dp,
}

impl Opening {
    pub fn new(share: f64, panel: Dp) -> Self {
        Self { share, panel }
    }

    pub fn share(self) -> f64 {
        self.share
    }

    pub fn height(self) -> Dp {
        self.panel * self.share
    }
}

impl Animatable for Opening {
    type Vector = Vector<1>;

    fn vector(&self) -> Vector<1> {
        self.height().vector()
    }

    fn visible_step(pixel: Dp) -> f64 {
        Dp::visible_step(pixel)
    }

    fn at(&self, uncovered: Vector<1>) -> Self {
        let share = if self.panel > Dp::ZERO {
            Dp::ZERO.at(uncovered) / self.panel
        } else {
            self.share
        };
        Self::new(share, self.panel)
    }

    fn retarget(&self, previous: &Self, current: Trajectory<Vector<1>>) -> Trajectory<Vector<1>> {
        let velocity = if previous.panel > Dp::ZERO {
            let ratio = (self.panel / previous.panel).min(f64::MAX);
            Vector(
                current
                    .velocity
                    .0
                    .map(|speed| (speed * ratio).clamp(-f64::MAX, f64::MAX)),
            )
        } else {
            Vector::zero()
        };
        let share = previous.at(current.position).share;
        Trajectory {
            position: Self::new(share, self.panel).vector(),
            velocity,
            end: self.vector(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lavashell_core::prelude::DpExt;

    #[test]
    fn an_opening_keeps_its_share_and_the_speed_of_its_share_on_a_panel_of_another_height() {
        let (low, high) = (Opening::new(1.0, 200.dp()), Opening::new(0.0, 400.dp()));
        let moving = Trajectory {
            position: Vector([50.0]),
            velocity: Vector([100.0]),
            end: low.vector(),
        };
        let carried = high.retarget(&low, moving);
        assert_eq!(carried.position, Vector([100.0]));
        assert_eq!(carried.velocity, Vector([200.0]));
        assert_eq!(carried.end, Vector([0.0]));
    }

    #[test]
    fn a_speed_carried_from_a_panel_of_almost_zero_height_saturates() {
        let (tiny, high) = (
            Opening::new(1.0, f64::MIN_POSITIVE.dp()),
            Opening::new(1.0, 400.dp()),
        );
        let carried = |speed: f64| {
            let moving = Trajectory {
                position: Vector([0.0]),
                velocity: Vector([speed]),
                end: tiny.vector(),
            };
            high.retarget(&tiny, moving).velocity
        };
        assert_eq!(carried(0.0), Vector([0.0]));
        assert_eq!(carried(1.0), Vector([f64::MAX]));
    }

    #[test]
    fn a_panel_without_height_is_at_the_share_of_its_end() {
        let shown = Opening::new(1.0, Dp::ZERO);
        assert_eq!(shown.at(Vector([0.0])), shown);
        let halfway = Trajectory {
            position: Vector([150.0]),
            velocity: Vector([300.0]),
            end: Vector([0.0]),
        };
        let carried = shown.retarget(&Opening::new(0.0, 300.dp()), halfway);
        assert_eq!(carried.velocity, Vector([0.0]));
        assert_eq!(carried.position, carried.end);
    }
}

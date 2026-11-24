// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::{
    Animatable, Dp, Finite, NonNegativeDp, NumberError, Positive, Trajectory, Vector, VectorSpace,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Opening {
    share: f64,
    panel: NonNegativeDp,
}

impl Opening {
    pub fn new(share: f64, panel: NonNegativeDp) -> Self {
        Self { share, panel }
    }

    pub fn share(self) -> f64 {
        self.share
    }

    pub fn height(self) -> Dp {
        self.panel.get() * self.share
    }
}

impl Animatable for Opening {
    type Vector = Vector<1>;

    fn vector(&self) -> Result<Vector<1>, NumberError> {
        self.height().vector()
    }

    fn visible_step(pixel: Dp) -> f64 {
        Dp::visible_step(pixel)
    }

    fn at(&self, uncovered: Vector<1>) -> Self {
        let share = if self.panel > NonNegativeDp::ZERO {
            Dp::ZERO.at(uncovered) / self.panel.get()
        } else {
            self.share
        };
        Self::new(share, self.panel)
    }

    fn retarget(
        &self,
        previous: &Self,
        current: Trajectory<Vector<1>>,
    ) -> Result<Trajectory<Vector<1>>, NumberError> {
        let velocity = match Positive::try_new(previous.panel.get().get()) {
            Ok(previous_panel) => current
                .velocity
                .scale(Finite::from(self.panel) / previous_panel),
            Err(_previous_panel_without_height) => Vector::zero(),
        };
        let share = previous.at(current.position).share;
        Ok(Trajectory {
            position: Self::new(share, self.panel).vector()?,
            velocity,
            end: self.vector()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lavashell_core::prelude::DpExt;

    #[test]
    fn an_opening_keeps_its_share_and_the_speed_of_its_share_on_a_panel_of_another_height()
    -> Result<(), NumberError> {
        let panel = |height: Dp| NonNegativeDp::try_new(height);
        let (low, high) = (
            Opening::new(1.0, panel(200.dp())?),
            Opening::new(0.0, panel(400.dp())?),
        );
        let moving = Trajectory {
            position: Vector::try_new([50.0])?,
            velocity: Vector::try_new([100.0])?,
            end: low.vector()?,
        };
        let carried = high.retarget(&low, moving)?;
        assert_eq!(carried.position, Vector::try_new([100.0])?);
        assert_eq!(carried.velocity, Vector::try_new([200.0])?);
        assert_eq!(carried.end, Vector::try_new([0.0])?);
        Ok(())
    }

    #[test]
    fn a_speed_carried_from_a_panel_of_almost_zero_height_saturates() -> Result<(), NumberError> {
        let (tiny, high) = (
            Opening::new(1.0, NonNegativeDp::try_new(f64::MIN_POSITIVE.dp())?),
            Opening::new(1.0, NonNegativeDp::try_new(400.dp())?),
        );
        let carried = |speed: f64| {
            let moving = Trajectory {
                position: Vector::try_new([0.0])?,
                velocity: Vector::try_new([speed])?,
                end: tiny.vector()?,
            };
            high.retarget(&tiny, moving).map(|carried| carried.velocity)
        };
        assert_eq!(carried(0.0)?, Vector::try_new([0.0])?);
        assert_eq!(carried(1.0)?, Vector::try_new([f64::MAX])?);
        Ok(())
    }

    #[test]
    fn a_panel_without_height_is_at_the_share_of_its_end() -> Result<(), NumberError> {
        let shown = Opening::new(1.0, NonNegativeDp::ZERO);
        assert_eq!(shown.at(Vector::try_new([0.0])?), shown);
        let halfway = Trajectory {
            position: Vector::try_new([150.0])?,
            velocity: Vector::try_new([300.0])?,
            end: Vector::try_new([0.0])?,
        };
        let carried = shown.retarget(
            &Opening::new(0.0, NonNegativeDp::try_new(300.dp())?),
            halfway,
        )?;
        assert_eq!(carried.velocity, Vector::try_new([0.0])?);
        assert_eq!(carried.position, carried.end);
        Ok(())
    }
}

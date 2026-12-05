// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::{ScrollPhysics, ScrollPhysicsError};
use lavashell_core::units::{Density, DpPerSecond, NumberError, Px};

#[derive(Clone, Copy, Debug)]
pub struct ScrollPhysicsReading {
    pub minimum_fling_pixels_per_second: i32,
    pub maximum_fling_pixels_per_second: i32,
    pub scroll_friction: f32,
    pub pixels_per_dp: f32,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum UnusableScrollPhysics {
    #[error("the pixels per dp give no display density")]
    Density(#[source] NumberError),
    #[error("the fling speeds and the friction give no scroll physics")]
    Physics(#[source] ScrollPhysicsError),
}

impl ScrollPhysicsReading {
    pub(crate) fn scroll_physics(self) -> Result<ScrollPhysics, UnusableScrollPhysics> {
        let density = Density::from_ratio(f64::from(self.pixels_per_dp), 1.0)
            .map_err(UnusableScrollPhysics::Density)?;
        let speed = |pixels_per_second: i32| {
            let pixels = Px::new(f64::from(pixels_per_second));
            DpPerSecond::new(density.to_dp(pixels).get())
        };
        ScrollPhysics::new(
            speed(self.minimum_fling_pixels_per_second),
            speed(self.maximum_fling_pixels_per_second),
            f64::from(self.scroll_friction),
        )
        .map_err(UnusableScrollPhysics::Physics)
    }
}

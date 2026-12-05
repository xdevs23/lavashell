// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::units::{Density, NumberError, Px, RefreshRate};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostDisplay {
    pub width: Px,
    pub height: Px,
    pub density: Density,
    pub refresh: Option<Duration>,
}

#[derive(Clone, Copy)]
pub struct DisplayReading {
    pub width: Px,
    pub height: Px,
    pub density_dpi: f64,
    pub refresh_rate: RefreshRate,
}

impl TryFrom<DisplayReading> for HostDisplay {
    type Error = NumberError;

    fn try_from(reading: DisplayReading) -> Result<Self, NumberError> {
        let density = Density::from_dpi(reading.density_dpi)?;
        Ok(Self {
            width: reading.width,
            height: reading.height,
            density,
            refresh: reading.refresh_rate.interval(),
        })
    }
}

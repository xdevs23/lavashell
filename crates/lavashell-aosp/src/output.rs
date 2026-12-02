// SPDX-License-Identifier: GPL-3.0-only
use crate::JavaObjectError;
use lavashell_core::units::{Density, Px, RefreshRate};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostDisplay {
    pub width: Px,
    pub height: Px,
    pub density: Density,
    pub refresh: Option<Duration>,
}

#[derive(Clone, Copy)]
pub(crate) struct DisplayReading {
    pub(crate) width: Px,
    pub(crate) height: Px,
    pub(crate) density_dpi: f64,
    pub(crate) refresh_rate: RefreshRate,
}

impl TryFrom<DisplayReading> for HostDisplay {
    type Error = JavaObjectError;

    fn try_from(reading: DisplayReading) -> Result<Self, JavaObjectError> {
        let density =
            Density::from_dpi(reading.density_dpi).map_err(JavaObjectError::ConvertDensity)?;
        Ok(Self {
            width: reading.width,
            height: reading.height,
            density,
            refresh: reading.refresh_rate.interval(),
        })
    }
}

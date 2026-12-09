// SPDX-License-Identifier: GPL-3.0-only
use crate::display::css_point;
use lavashell_core::geometry::{Point, Size};
use lavashell_core::units::PositiveDp;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelInput {
    pub x: f64,
    pub y: f64,
    pub delta_x: f64,
    pub delta_y: f64,
    pub delta_mode: DeltaMode,
    pub control: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaMode {
    Pixel,
    Line,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the wheel delta mode {0} is not a known unit")]
pub struct UnknownDeltaMode(pub u32);

// https://www.w3.org/TR/2026/WD-uievents-20260210/#dom-wheelevent-deltamode
impl TryFrom<u32> for DeltaMode {
    type Error = UnknownDeltaMode;

    fn try_from(mode: u32) -> Result<Self, UnknownDeltaMode> {
        match mode {
            0 => Ok(Self::Pixel),
            1 => Ok(Self::Line),
            2 => Ok(Self::Page),
            unknown => Err(UnknownDeltaMode(unknown)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WheelUnits {
    pub(crate) line: PositiveDp,
    pub(crate) page: Size,
}

impl WheelInput {
    pub(crate) fn zooms_page(&self) -> bool {
        self.control
    }

    pub(crate) fn position(&self) -> Option<Point> {
        css_point(self.x, self.y)
    }

    pub(crate) fn scroll_delta(&self, units: WheelUnits) -> Option<Point> {
        let line = units.line.get();
        let delta = match self.delta_mode {
            DeltaMode::Pixel => css_point(self.delta_x, self.delta_y)?,
            DeltaMode::Line => Point::new(line * self.delta_x, line * self.delta_y),
            DeltaMode::Page => Point::new(
                units.page.width * self.delta_x,
                units.page.height * self.delta_y,
            ),
        };
        let moves = delta != Point::default();
        (moves && delta.x.is_finite() && delta.y.is_finite()).then_some(delta)
    }
}

#[cfg(test)]
mod tests;

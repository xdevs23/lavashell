// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::color::Gamut;
use lavashell_core::prelude::Color;
use lavashell_draw::{DrawError, LinearRec2020, UnitInterval, WorkingColor};

pub(crate) fn working_color(color: Color) -> Result<WorkingColor, DrawError> {
    let [r, g, b] = color.to_linear(Gamut::Rec2020);
    Ok(WorkingColor::new(
        LinearRec2020::new(r, g, b)?,
        UnitInterval::new(color.alpha())?,
    ))
}

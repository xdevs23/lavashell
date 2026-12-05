// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::decoded_box;
use crate::lens::LensField;
use crate::optics::refracted;
use lavashell_draw::{DrawError, WorkingPixel};
use lavashell_draw_glass::RoundedLensParameters;
use lavashell_test_draw_reference_programs::ProgramSite;

pub(crate) fn refract_through_rounded_box(
    parameters: &RoundedLensParameters,
    _no_elements: &[()],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, DrawError> {
    let shape = decoded_box(parameters.shape)?;
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    refracted(
        parameters.optics,
        LensField::of_box(shape, [x, y]),
        shape.exact([x, y]).distance,
        site,
    )
}

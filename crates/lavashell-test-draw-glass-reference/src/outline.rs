// SPDX-License-Identifier: GPL-3.0-only
use crate::lens::LensField;
use crate::optics::refracted;
use lavashell_draw::{ContourField, DrawError, FlatSegment, WorkingPixel};
use lavashell_draw_glass::{EncodedSegment, OutlineLensParameters};
use lavashell_test_draw_reference_programs::ProgramSite;

pub(crate) fn refract_through_outline(
    parameters: &OutlineLensParameters,
    segments: &[EncodedSegment],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, DrawError> {
    let outline = ContourField::of_outward_segments(
        (segments.iter())
            .map(|segment| {
                FlatSegment::new(segment.start.map(f64::from), segment.end.map(f64::from))
            })
            .collect::<Result<_, _>>()?,
    );
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    refracted(
        parameters.optics,
        LensField::of_contour(&outline, [x, y], f64::from(parameters.lens_radius)),
        outline.exact([x, y]).distance,
        site,
    )
}

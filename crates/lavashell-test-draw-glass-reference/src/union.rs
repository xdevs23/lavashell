// SPDX-License-Identifier: GPL-3.0-only
use crate::encoding::decoded_box;
use crate::exact_field::union_of_exact_fields;
use crate::lens::LensField;
use crate::optics::refracted;
use lavashell_draw::{DrawError, PixelRect, RoundedBox, WorkingPixel};
use lavashell_draw_glass::{EncodedBox, UnionLensParameters};
use lavashell_test_draw_reference_programs::ProgramSite;

pub(crate) fn refract_through_box_union(
    parameters: &UnionLensParameters,
    rest: &[EncodedBox],
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, DrawError> {
    let blend = f64::from(parameters.blend);
    let ([x, y], [width, height]) = (
        parameters.extent_origin.map(f64::from),
        parameters.extent_size.map(f64::from),
    );
    let extent = RoundedBox::sharp(PixelRect::from_origin_size(x, y, width, height)?);
    let first = decoded_box(parameters.first)?;
    let members = (rest.iter())
        .map(|&member| decoded_box(member))
        .collect::<Result<Vec<_>, _>>()?;
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    let point = [x, y];
    let lens = LensField::of_union(
        LensField::of_box(first, point),
        members
            .iter()
            .map(|&member| LensField::of_box(member, point)),
        blend,
        LensField::of_box(extent, point),
    );
    let exact = union_of_exact_fields(
        first.exact(point),
        members.iter().map(|member| member.exact(point)),
        blend,
        extent.exact(point),
    );
    refracted(parameters.optics, lens, exact.distance, site)
}

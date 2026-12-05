// SPDX-License-Identifier: GPL-3.0-only
use crate::lens::LensField;
use lavashell_draw::{DrawError, VectorPoint, WorkingPixel};
use lavashell_draw_glass::EncodedOptics;
use lavashell_test_draw_reference_programs::ProgramSite;

const LIGHT_DIRECTION: [f64; 2] = [-0.6, -0.8];
const RIM_FALLOFF: f64 = 3.0;

pub(crate) fn refracted(
    optics: EncodedOptics,
    lens: LensField,
    rim_distance: f64,
    site: &ProgramSite<'_>,
) -> Result<WorkingPixel, DrawError> {
    let [refraction, dispersion, rim] =
        [optics.refraction, optics.dispersion, optics.rim].map(f64::from);
    let local = site.local()?;
    let (x, y) = (local.x(), local.y());
    let [along_x, along_y] = lens.field.gradient;
    let strength = libm::exp(lens.field.distance.min(0.0) / lens.length);
    let sample = |shift: f64| {
        let reach = strength * shift;
        let shifted = VectorPoint::new(x - along_x * reach, y - along_y * reach)?;
        (site.input_at(shifted)).map(WorkingPixel::channels)
    };
    let [_red_shifts_less, green, _blue_shifts_further, alpha] = sample(refraction)?;
    let red = sample(refraction - dispersion)?;
    let blue = sample(refraction + dispersion)?;
    let carried = |channel: f64, carrier_alpha: f64| {
        if carrier_alpha > 0.0 {
            channel * alpha / carrier_alpha
        } else {
            0.0
        }
    };
    let facing = (along_x * LIGHT_DIRECTION[0] + along_y * LIGHT_DIRECTION[1]).max(0.0);
    let shine = facing * facing * facing * rim * libm::exp(-rim_distance.abs() / RIM_FALLOFF);
    Ok(WorkingPixel::new([
        carried(red[0], red[3]) + shine,
        green + shine,
        carried(blue[2], blue[3]) + shine,
        (alpha + shine).min(1.0),
    ])?)
}

// SPDX-License-Identifier: GPL-3.0-only
use super::{LinearRec2020, OklchColor, WorkingColor, WorkingPixel, linear_to_srgb};
use lavashell_enum_values::enum_with_values;

pub const ACHROMATIC_CHROMA: f64 = 1e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InterpolationSpace {
    LinearRec2020,
    Srgb,
    Oklab,
    Oklch(HuePath),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum HuePath {
        Shorter,
        Longer,
        Increasing,
        Decreasing,
    }

    pub const ALL;
}

impl InterpolationSpace {
    pub const ALL: [Self; 7] = [
        Self::LinearRec2020,
        Self::Srgb,
        Self::Oklab,
        Self::Oklch(HuePath::Shorter),
        Self::Oklch(HuePath::Longer),
        Self::Oklch(HuePath::Increasing),
        Self::Oklch(HuePath::Decreasing),
    ];
}

impl InterpolationSpace {
    #[must_use]
    pub fn coordinates_of(self, color: LinearRec2020) -> [f64; 3] {
        match self {
            Self::LinearRec2020 => color.channels(),
            Self::Srgb => color.to_srgb_linear().map(linear_to_srgb),
            Self::Oklab => color.to_oklab(),
            Self::Oklch(_) => {
                let OklchColor { l, c, h } = color.to_oklch();
                [l, c, h]
            }
        }
    }
}

impl HuePath {
    fn turn(self, from: f64, to: f64) -> f64 {
        let difference = to - from;
        match self {
            Self::Shorter if difference > 180.0 => difference - 360.0,
            Self::Shorter if difference < -180.0 => difference + 360.0,
            Self::Longer if 0.0 < difference && difference < 180.0 => difference - 360.0,
            Self::Longer if -180.0 < difference && difference <= 0.0 => difference + 360.0,
            Self::Increasing if difference < 0.0 => difference + 360.0,
            Self::Decreasing if difference > 0.0 => difference - 360.0,
            Self::Shorter | Self::Longer | Self::Increasing | Self::Decreasing => difference,
        }
    }
}

pub(crate) fn interpolate_colors(
    start: WorkingColor,
    end: WorkingColor,
    fraction: f64,
    space: InterpolationSpace,
) -> WorkingPixel {
    let fraction = fraction.clamp(0.0, 1.0);
    let (start_alpha, end_alpha) = (start.alpha.get(), end.alpha.get());
    let alpha = start_alpha + (end_alpha - start_alpha) * fraction;
    let premultiplied_mix = |from: [f64; 3], to: [f64; 3]| -> [f64; 3] {
        WorkingPixel::premultiplied(from, start_alpha)
            .lerp(WorkingPixel::premultiplied(to, end_alpha), fraction)
            .unpremultiplied()
    };
    let mixed_coordinates = || {
        premultiplied_mix(
            space.coordinates_of(start.rgb),
            space.coordinates_of(end.rgb),
        )
    };
    let rgb = match space {
        InterpolationSpace::LinearRec2020 => {
            return start
                .to_premultiplied()
                .lerp(end.to_premultiplied(), fraction);
        }
        InterpolationSpace::Srgb => LinearRec2020::from_srgb_encoded(mixed_coordinates()),
        InterpolationSpace::Oklab => LinearRec2020::from_oklab(mixed_coordinates()),
        InterpolationSpace::Oklch(path) => {
            let (from, to) = (start.rgb.to_oklch(), end.rgb.to_oklch());
            let [lightness, chroma, _hue_is_interpolated_on_its_path] =
                premultiplied_mix([from.l, from.c, 0.0], [to.l, to.c, 0.0]);
            LinearRec2020::from_oklch(OklchColor {
                l: lightness,
                c: chroma,
                h: interpolate_hue(hue(from, start_alpha), hue(to, end_alpha), fraction, path),
            })
        }
    };
    WorkingPixel::premultiplied(rgb.channels(), alpha)
}

fn hue(color: OklchColor, alpha: f64) -> Option<f64> {
    (color.c >= ACHROMATIC_CHROMA && alpha > 0.0).then_some(color.h)
}

fn interpolate_hue(from: Option<f64>, to: Option<f64>, fraction: f64, path: HuePath) -> f64 {
    match (from, to) {
        (None, None) => 0.0,
        (None, Some(hue)) | (Some(hue), None) => hue,
        (Some(from), Some(to)) => {
            let (from, to) = (from.rem_euclid(360.0), to.rem_euclid(360.0));
            (from + path.turn(from, to) * fraction).rem_euclid(360.0)
        }
    }
}

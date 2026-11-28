// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::color::WorkingColor;
use crate::geometry::{
    AffineTransform, EllipseRadii, NormalizedCornerRadii, PixelRect, RoundedRect,
};
use crate::scalar::PositiveScalar;
use crate::shape::RoundedRectShape;
use lavashell_enum_values::enum_with_values;
use std::f64::consts::{PI, SQRT_2, TAU};

pub const SHADOW_REACH_SIGMAS: f64 = 4.5;

// https://dlmf.nist.gov/3.5#v
const GAUSS_LEGENDRE_8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ShadowInterior {
        Drawn,
        Cut,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedShadow {
    pub caster: RoundedRect,
    pub sigma: PositiveScalar,
    pub color: WorkingColor,
    pub interior: ShadowInterior,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowParameters {
    rect: PixelRect,
    radii: NormalizedCornerRadii,
    sigma: PositiveScalar,
    reach: f64,
    interior: ShadowInterior,
    local_from_device: AffineTransform,
    bounds: PixelRect,
}

impl ShadowParameters {
    pub(crate) fn lowered(
        shadow: &RoundedShadow,
        transform: AffineTransform,
    ) -> Result<(Self, RoundedRectShape), DrawError> {
        let caster = RoundedRectShape::new(shadow.caster, transform)?;
        let reach = shadow.sigma.get() * SHADOW_REACH_SIGMAS;
        let parameters = Self {
            rect: caster.rect(),
            radii: caster.radii(),
            sigma: shadow.sigma,
            reach,
            interior: shadow.interior,
            local_from_device: transform.inverse()?,
            bounds: transform.transform_rect_bounds(caster.rect().grown(reach)?)?,
        };
        Ok((parameters, caster))
    }

    #[must_use]
    pub const fn sigma(&self) -> PositiveScalar {
        self.sigma
    }

    #[must_use]
    pub const fn reach(&self) -> f64 {
        self.reach
    }

    #[must_use]
    pub const fn interior(&self) -> ShadowInterior {
        self.interior
    }

    #[must_use]
    pub const fn local_from_device(&self) -> AffineTransform {
        self.local_from_device
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub fn density_at(&self, x: f64, y: f64) -> f64 {
        let (local_x, local_y) = self.local_from_device.apply(x, y);
        self.density(local_x, local_y, 0.0)
    }

    pub(crate) fn density_over_pixel(&self, pixel: PixelRect) -> f64 {
        let center = (
            f64::midpoint(pixel.min_x(), pixel.max_x()),
            f64::midpoint(pixel.min_y(), pixel.max_y()),
        );
        let (local_x, local_y) = self.local_from_device.apply(center.0, center.1);
        let [
            [x_per_device_x, x_per_device_y],
            _y_does_not_widen_a_pixel_row,
        ] = self.local_from_device.linear();
        self.density(
            local_x,
            local_y,
            f64::midpoint(x_per_device_x.abs(), x_per_device_y.abs()),
        )
    }

    fn density(&self, x: f64, y: f64, half_width: f64) -> f64 {
        let rect = self.rect;
        let radii = self.radii;
        let (low, high) = (
            (y - self.reach).max(rect.min_y()),
            (y + self.reach).min(rect.max_y()),
        );
        if high <= low {
            return 0.0;
        }
        let straight_top = rect.min_y() + radii.top_left().y().max(radii.top_right().y());
        let straight_bottom = rect.max_y() - radii.bottom_left().y().max(radii.bottom_right().y());
        let mut breaks = [
            low,
            high,
            y,
            rect.min_y() + radii.top_left().y(),
            rect.min_y() + radii.top_right().y(),
            rect.max_y() - radii.bottom_right().y(),
            rect.max_y() - radii.bottom_left().y(),
        ]
        .map(|edge| edge.clamp(low, high));
        breaks.sort_by(f64::total_cmp);
        let density: f64 = (breaks.windows(2))
            .filter(|window| window[1] > window[0])
            .map(|window| {
                let (from, to) = (window[0], window[1]);
                let middle = f64::midpoint(from, to);
                if straight_top <= middle && middle <= straight_bottom {
                    self.x_share(x, half_width, rect.min_x(), rect.max_x())
                        * self.gaussian_interval(y, from, to)
                } else {
                    self.curved_window_integral(x, y, half_width, (from, to))
                }
            })
            .sum();
        density.clamp(0.0, 1.0)
    }

    fn scale(&self) -> f64 {
        1.0 / (SQRT_2 * self.sigma.get())
    }

    fn gaussian_interval(&self, at: f64, low: f64, high: f64) -> f64 {
        let scale = self.scale();
        0.5 * (libm::erf((high - at) * scale) - libm::erf((low - at) * scale))
    }

    fn x_share(&self, x: f64, half_width: f64, low: f64, high: f64) -> f64 {
        if half_width <= 0.0 {
            return self.gaussian_interval(x, low, high);
        }
        let scale = self.scale();
        let erf_integral = |u: f64| u * libm::erf(u) + libm::exp(-u * u) / libm::sqrt(PI);
        let (left, right) = (x - half_width, x + half_width);
        let through =
            |edge: f64| erf_integral((edge - left) * scale) - erf_integral((edge - right) * scale);
        0.5 * (through(high) - through(low)) / (scale * 2.0 * half_width)
    }

    fn curved_window_integral(
        &self,
        x: f64,
        y: f64,
        half_width: f64,
        (from, to): (f64, f64),
    ) -> f64 {
        let sigma = self.sigma.get();
        let (middle, half) = (f64::midpoint(from, to), 0.5 * (to - from));
        let normalization = 1.0 / (libm::sqrt(TAU) * sigma);
        let sum: f64 = (GAUSS_LEGENDRE_8.iter())
            .filter_map(|&(node, weight)| {
                let at = middle + half * node;
                let (low, high) = rounded_rect_x_span(at, self.rect, self.radii);
                (high > low).then(|| {
                    let offset = (at - y) / sigma;
                    weight
                        * self.x_share(x, half_width, low, high)
                        * normalization
                        * libm::exp(-0.5 * offset * offset)
                })
            })
            .sum();
        sum * half
    }
}

fn rounded_rect_x_span(y: f64, rect: PixelRect, radii: NormalizedCornerRadii) -> (f64, f64) {
    let inset = |top: (f64, f64), bottom: (f64, f64)| {
        let corner = |(radius_x, radius_y): (f64, f64), depth: f64| {
            let fraction = depth / radius_y;
            radius_x - radius_x * libm::sqrt((1.0 - fraction * fraction).max(0.0))
        };
        if top.1 > 0.0 && y < rect.min_y() + top.1 {
            corner(top, rect.min_y() + top.1 - y)
        } else if bottom.1 > 0.0 && y > rect.max_y() - bottom.1 {
            corner(bottom, y - (rect.max_y() - bottom.1))
        } else {
            0.0
        }
    };
    let pair = |corner: EllipseRadii| (corner.x(), corner.y());
    (
        rect.min_x() + inset(pair(radii.top_left()), pair(radii.bottom_left())),
        rect.max_x() - inset(pair(radii.top_right()), pair(radii.bottom_right())),
    )
}

#[cfg(test)]
mod tests;

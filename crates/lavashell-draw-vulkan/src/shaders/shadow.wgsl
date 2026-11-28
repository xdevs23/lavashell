// SPDX-License-Identifier: GPL-3.0-only
// https://dlmf.nist.gov/3.5#v
const GAUSS_LEGENDRE_NODES: array<f32, 8> = array<f32, 8>(
    -0.9602898564975363, -0.7966664774136267, -0.525532409916329, -0.1834346424956498,
    0.1834346424956498, 0.525532409916329, 0.7966664774136267, 0.9602898564975363,
);
const GAUSS_LEGENDRE_WEIGHTS: array<f32, 8> = array<f32, 8>(
    0.1012285362903763, 0.2223810344533745, 0.3137066458778873, 0.362683783378362,
    0.362683783378362, 0.3137066458778873, 0.2223810344533745, 0.1012285362903763,
);
const SQRT_PI: f32 = 1.7724538509055159;
const SQRT_TAU: f32 = 2.5066282746310002;

struct Shadow {
    sigma: f32,
    reach: f32,
    rect: vec4<f32>,
    top_left: vec2<f32>,
    top_right: vec2<f32>,
    bottom_right: vec2<f32>,
    bottom_left: vec2<f32>,
};

// https://personal.math.ubc.ca/~cbm/aands/page_299.htm
fn erf(x: f32) -> f32 {
    let magnitude = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * magnitude);
    let polynomial = ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t;
    return sign(x) * (1.0 - polynomial * exp(-magnitude * magnitude));
}

fn scale_of(shadow: Shadow) -> f32 {
    return 1.0 / (sqrt(2.0) * shadow.sigma);
}

fn gaussian_interval(shadow: Shadow, at: f32, low: f32, high: f32) -> f32 {
    let scale = scale_of(shadow);
    return 0.5 * (erf((high - at) * scale) - erf((low - at) * scale));
}

fn erf_integral(u: f32) -> f32 {
    return u * erf(u) + exp(-u * u) / SQRT_PI;
}

fn x_share(shadow: Shadow, x: f32, half_width: f32, low: f32, high: f32) -> f32 {
    if (half_width <= 0.0) {
        return gaussian_interval(shadow, x, low, high);
    }
    let scale = scale_of(shadow);
    let through_high = erf_integral((high - x + half_width) * scale) - erf_integral((high - x - half_width) * scale);
    let through_low = erf_integral((low - x + half_width) * scale) - erf_integral((low - x - half_width) * scale);
    return 0.5 * (through_high - through_low) / (scale * 2.0 * half_width);
}

fn corner_inset(radius: vec2<f32>, depth: f32) -> f32 {
    let fraction = depth / radius.y;
    return radius.x - radius.x * sqrt(max(1.0 - fraction * fraction, 0.0));
}

fn side_inset(shadow: Shadow, y: f32, top: vec2<f32>, bottom: vec2<f32>) -> f32 {
    if (top.y > 0.0 && y < shadow.rect.y + top.y) {
        return corner_inset(top, shadow.rect.y + top.y - y);
    }
    if (bottom.y > 0.0 && y > shadow.rect.w - bottom.y) {
        return corner_inset(bottom, y - (shadow.rect.w - bottom.y));
    }
    return 0.0;
}

fn curved_window_integral(shadow: Shadow, x: f32, y: f32, half_width: f32, low: f32, high: f32) -> f32 {
    let middle = 0.5 * (low + high);
    let half = 0.5 * (high - low);
    let normalization = 1.0 / (SQRT_TAU * shadow.sigma);
    var sum = 0.0;
    for (var node = 0; node < 8; node++) {
        let at = middle + half * GAUSS_LEGENDRE_NODES[node];
        let low = shadow.rect.x + side_inset(shadow, at, shadow.top_left, shadow.bottom_left);
        let high = shadow.rect.z - side_inset(shadow, at, shadow.top_right, shadow.bottom_right);
        if (high > low) {
            let offset = (at - y) / shadow.sigma;
            sum += GAUSS_LEGENDRE_WEIGHTS[node] * x_share(shadow, x, half_width, low, high) * normalization * exp(-0.5 * offset * offset);
        }
    }
    return sum * half;
}

fn shadow_density(shadow: Shadow, x: f32, y: f32, half_width: f32) -> f32 {
    let rect = shadow.rect;
    let low = max(y - shadow.reach, rect.y);
    let high = min(y + shadow.reach, rect.w);
    if (high <= low) {
        return 0.0;
    }
    let straight_top = rect.y + max(shadow.top_left.y, shadow.top_right.y);
    let straight_bottom = rect.w - max(shadow.bottom_left.y, shadow.bottom_right.y);
    var breaks = array<f32, 7>(
        low,
        high,
        y,
        rect.y + shadow.top_left.y,
        rect.y + shadow.top_right.y,
        rect.w - shadow.bottom_right.y,
        rect.w - shadow.bottom_left.y,
    );
    for (var index = 0; index < 7; index++) {
        breaks[index] = clamp(breaks[index], low, high);
    }
    for (var index = 1; index < 7; index++) {
        let value = breaks[index];
        var place = index;
        while (place > 0 && breaks[place - 1] > value) {
            breaks[place] = breaks[place - 1];
            place--;
        }
        breaks[place] = value;
    }
    var density = 0.0;
    for (var index = 0; index < 6; index++) {
        let low = breaks[index];
        let high = breaks[index + 1];
        if (high > low) {
            let middle = 0.5 * (low + high);
            if (straight_top <= middle && middle <= straight_bottom) {
                density += x_share(shadow, x, half_width, rect.x, rect.z) * gaussian_interval(shadow, y, low, high);
            } else {
                density += curved_window_integral(shadow, x, y, half_width, low, high);
            }
        }
    }
    return clamp(density, 0.0, 1.0);
}

fn shadow_density_over_pixel(record: u32, origin: vec2<f32>) -> f32 {
    let x_row = paint_at(record);
    let y_row = paint_at(record + 1u);
    let corners = paint_at(record + 3u);
    let lower_corners = paint_at(record + 4u);
    let shadow = Shadow(
        x_row.w,
        y_row.w,
        paint_at(record + 2u),
        corners.xy,
        corners.zw,
        lower_corners.xy,
        lower_corners.zw,
    );
    let center = vec3<f32>(origin + vec2<f32>(0.5), 1.0);
    let half_width = 0.5 * (abs(x_row.x) + abs(x_row.y));
    return shadow_density(shadow, dot(x_row.xyz, center), dot(y_row.xyz, center), half_width);
}

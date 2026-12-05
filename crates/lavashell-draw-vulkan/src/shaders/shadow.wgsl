// SPDX-License-Identifier: GPL-3.0-only
// https://dlmf.nist.gov/3.5#v
const GAUSS_LEGENDRE_NODES: vec4<f32> = vec4<f32>(
    0.1834346424956498, 0.525532409916329, 0.7966664774136267, 0.9602898564975363,
);
const GAUSS_LEGENDRE_WEIGHTS: vec4<f32> = vec4<f32>(
    0.362683783378362, 0.3137066458778873, 0.2223810344533745, 0.1012285362903763,
);
const GAUSS_LEGENDRE_NODE_PAIRS: u32 = 4u;
const SHADOW_BANDS: u32 = 5u;
const SHADOW_MIDDLE_BAND: u32 = 2u;
const SQRT_PI: f32 = 1.7724538509055159;
const SQRT_TAU: f32 = 2.5066282746310002;
const FRAC_1_SQRT_2: f32 = 0.7071067811865476;
const F32_MIN_POSITIVE: f32 = 0x1p-126f;
const F32_EPSILON: f32 = 0x1p-23f;
const FACTORIAL_NINE: f32 = 362880.0;
const GAUSSIAN_SEVENTH_DERIVATIVE_PEAK: f32 = 14.178;
const AVERAGING_SERIES_REMAINDER_PER_EIGHTH_POWER: f32 = GAUSSIAN_SEVENTH_DERIVATIVE_PEAK / FACTORIAL_NINE;
// https://personal.math.ubc.ca/~cbm/aands/page_299.htm
const ERF_ERROR_BOUND: f32 = 1.5e-7;
const SERIES_HALF_WIDTH_IN_SIGMAS_SQUARED_LIMIT: f32 = sqrt(sqrt(0.5 * ERF_ERROR_BOUND / AVERAGING_SERIES_REMAINDER_PER_EIGHTH_POWER));

struct RoundedCaster {
    edges: vec4<f32>,
    top_left: vec2<f32>,
    top_right: vec2<f32>,
    bottom_right: vec2<f32>,
    bottom_left: vec2<f32>,
};

struct ShadowAroundPixel {
    caster: RoundedCaster,
    reach: f32,
    inverse_sigma: f32,
    erf_scale: f32,
    gaussian_peak: f32,
    half_width: f32,
    half_width_in_sigmas_squared: f32,
};

struct ErfTerms {
    value: f32,
    gaussian: f32,
};

fn erf_terms(u: f32) -> ErfTerms {
    let magnitude = abs(u);
    let t = 1.0 / (1.0 + 0.3275911 * magnitude);
    let polynomial = ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t;
    let gaussian = exp(-magnitude * magnitude);
    return ErfTerms(sign(u) * (1.0 - polynomial * gaussian), gaussian);
}

fn erf_integral(u: f32) -> f32 {
    let terms = erf_terms(u);
    return u * terms.value + terms.gaussian / SQRT_PI;
}

fn cdf_within_reach(shadow: ShadowAroundPixel, distance: f32) -> f32 {
    if (distance >= shadow.reach) {
        return 1.0;
    }
    if (distance <= -shadow.reach) {
        return 0.0;
    }
    return 0.5 + 0.5 * erf_terms(distance * shadow.erf_scale).value;
}

fn gaussian_interval(shadow: ShadowAroundPixel, low: f32, high: f32) -> f32 {
    return cdf_within_reach(shadow, high) - cdf_within_reach(shadow, low);
}

fn pixel_averaged_cdf_by_series(shadow: ShadowAroundPixel, distance: f32) -> f32 {
    let terms = erf_terms(distance * shadow.erf_scale);
    let t = distance * shadow.inverse_sigma;
    let t_squared = t * t;
    let half_width_squared = shadow.half_width_in_sigmas_squared;
    let sixth_power_term = ((t_squared - 10.0) * t_squared + 15.0) / 5040.0;
    let fourth_power_terms = (t_squared - 3.0) / 120.0 + half_width_squared * sixth_power_term;
    let correction = t * half_width_squared * (1.0 / 6.0 + half_width_squared * fourth_power_terms);
    return 0.5 + 0.5 * terms.value - terms.gaussian / SQRT_TAU * correction;
}

fn pixel_averaged_cdf_in_closed_form(shadow: ShadowAroundPixel, distance: f32) -> f32 {
    let u = distance * shadow.erf_scale;
    let half_width = shadow.half_width * shadow.erf_scale;
    return 0.5 + 0.25 * (erf_integral(u + half_width) - erf_integral(u - half_width)) / half_width;
}

fn pixel_averaged_cdf(shadow: ShadowAroundPixel, distance: f32) -> f32 {
    let reach = shadow.reach + shadow.half_width;
    if (distance >= reach) {
        return 1.0;
    }
    if (distance <= -reach) {
        return 0.0;
    }
    if (shadow.half_width_in_sigmas_squared <= SERIES_HALF_WIDTH_IN_SIGMAS_SQUARED_LIMIT) {
        return pixel_averaged_cdf_by_series(shadow, distance);
    }
    return pixel_averaged_cdf_in_closed_form(shadow, distance);
}

fn x_share(shadow: ShadowAroundPixel, low: f32, high: f32) -> f32 {
    return pixel_averaged_cdf(shadow, high) - pixel_averaged_cdf(shadow, low);
}

fn corner_inset(radius: vec2<f32>, depth: f32) -> f32 {
    let fraction = depth / radius.y;
    return radius.x - radius.x * sqrt(max(1.0 - fraction * fraction, 0.0));
}

fn side_inset(caster: RoundedCaster, at: f32, top: vec2<f32>, bottom: vec2<f32>) -> f32 {
    if (top.y > 0.0 && at < caster.edges.y + top.y) {
        return corner_inset(top, caster.edges.y + top.y - at);
    }
    if (bottom.y > 0.0 && at > caster.edges.w - bottom.y) {
        return corner_inset(bottom, at - (caster.edges.w - bottom.y));
    }
    return 0.0;
}

fn x_span(caster: RoundedCaster, at: f32) -> vec2<f32> {
    return vec2<f32>(
        caster.edges.x + side_inset(caster, at, caster.top_left, caster.bottom_left),
        caster.edges.z - side_inset(caster, at, caster.top_right, caster.bottom_right),
    );
}

fn curved_node(shadow: ShadowAroundPixel, at: f32, weight: f32) -> f32 {
    let span = x_span(shadow.caster, at);
    if (span.y <= span.x) {
        return 0.0;
    }
    let offset = at * shadow.inverse_sigma;
    return weight * x_share(shadow, span.x, span.y) * exp(-0.5 * offset * offset);
}

fn curved_window_integral(shadow: ShadowAroundPixel, low: f32, high: f32) -> f32 {
    if (high <= low) {
        return 0.0;
    }
    let middle = 0.5 * (low + high);
    let half = 0.5 * (high - low);
    var sum = 0.0;
    for (var pair = 0u; pair < GAUSS_LEGENDRE_NODE_PAIRS; pair++) {
        let mirrored_nodes = vec2<f32>(-GAUSS_LEGENDRE_NODES[pair], GAUSS_LEGENDRE_NODES[pair]);
        var pair_sum = 0.0;
        for (var side = 0u; side < 2u; side++) {
            pair_sum += curved_node(shadow, middle + half * mirrored_nodes[side], GAUSS_LEGENDRE_WEIGHTS[pair]);
        }
        sum += pair_sum;
    }
    return sum * (half * shadow.gaussian_peak);
}

fn curved_band_density(shadow: ShadowAroundPixel, band: vec2<f32>) -> f32 {
    let pixel_row = clamp(0.0, band.x, band.y);
    let splits = vec3<f32>(band.x, pixel_row, band.y);
    var density = 0.0;
    for (var part = 0u; part < 2u; part++) {
        density += curved_window_integral(shadow, splits[part], splits[part + 1u]);
    }
    return density;
}

fn shadow_density(shadow: ShadowAroundPixel) -> f32 {
    let caster = shadow.caster.edges;
    let window = vec2<f32>(max(-shadow.reach, caster.y), min(shadow.reach, caster.w));
    if (window.y <= window.x) {
        return 0.0;
    }
    let full_share = x_share(shadow, caster.x, caster.z);
    if (full_share == 0.0) {
        return 0.0;
    }
    let both_top_corners_end = caster.y + min(shadow.caster.top_left.y, shadow.caster.top_right.y);
    let straight_top = caster.y + max(shadow.caster.top_left.y, shadow.caster.top_right.y);
    let straight_bottom = caster.w - max(shadow.caster.bottom_left.y, shadow.caster.bottom_right.y);
    let both_bottom_corners_start = caster.w - min(shadow.caster.bottom_left.y, shadow.caster.bottom_right.y);
    let middle_top = min(straight_top, straight_bottom);
    let middle_bottom = max(straight_top, straight_bottom);
    var bands = array<vec2<f32>, SHADOW_BANDS>(
        vec2<f32>(caster.y, both_top_corners_end),
        vec2<f32>(both_top_corners_end, middle_top),
        vec2<f32>(middle_top, middle_bottom),
        vec2<f32>(middle_bottom, both_bottom_corners_start),
        vec2<f32>(both_bottom_corners_start, caster.w),
    );
    var density = 0.0;
    for (var band = 0u; band < SHADOW_BANDS; band++) {
        let clipped = vec2<f32>(max(bands[band].x, window.x), min(bands[band].y, window.y));
        if (clipped.y <= clipped.x) {
            continue;
        }
        if (band == SHADOW_MIDDLE_BAND && straight_top <= straight_bottom) {
            density += full_share * gaussian_interval(shadow, clipped.x, clipped.y);
        } else {
            density += curved_band_density(shadow, clipped);
        }
    }
    return clamp(density, 0.0, 1.0);
}

fn step_at(distance: f32) -> f32 {
    return 0.5 + 0.5 * sign(distance);
}

fn pixel_averaged_step(distance: f32, half_width: f32) -> f32 {
    if (half_width > 0.0) {
        return saturate(0.5 + 0.5 * distance / half_width);
    }
    return step_at(distance);
}

fn sharp_caster_density(caster: RoundedCaster, half_width: f32) -> f32 {
    let y_share = step_at(caster.edges.w) - step_at(caster.edges.y);
    let span = x_span(caster, 0.0);
    let x_share = pixel_averaged_step(span.y, half_width) - pixel_averaged_step(span.x, half_width);
    return clamp(y_share * x_share, 0.0, 1.0);
}

fn blur_is_finer_than_f32_resolves(sigma: f32, half_width: f32) -> bool {
    return sigma < max(F32_MIN_POSITIVE, half_width * F32_EPSILON);
}

fn shadow_density_over_pixel(record: u32, origin: vec2<f32>) -> f32 {
    let x_row = frame_floats_at(record);
    let y_row = frame_floats_at(record + 1u);
    let corners = frame_floats_at(record + 3u);
    let lower_corners = frame_floats_at(record + 4u);
    let center = vec3<f32>(origin + vec2<f32>(0.5), 1.0);
    let x = dot(x_row.xyz, center);
    let y = dot(y_row.xyz, center);
    let caster = RoundedCaster(
        frame_floats_at(record + 2u) - vec4<f32>(x, y, x, y),
        corners.xy,
        corners.zw,
        lower_corners.xy,
        lower_corners.zw,
    );
    let sigma = x_row.w;
    let half_width = 0.5 * (abs(x_row.x) + abs(x_row.y));
    if (blur_is_finer_than_f32_resolves(sigma, half_width)) {
        return sharp_caster_density(caster, half_width);
    }
    let inverse_sigma = 1.0 / sigma;
    let half_width_in_sigmas = half_width * inverse_sigma;
    return shadow_density(ShadowAroundPixel(
        caster,
        y_row.w,
        inverse_sigma,
        inverse_sigma * FRAC_1_SQRT_2,
        inverse_sigma / SQRT_TAU,
        half_width,
        half_width_in_sigmas * half_width_in_sigmas,
    ));
}

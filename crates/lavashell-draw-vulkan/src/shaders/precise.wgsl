// SPDX-License-Identifier: GPL-3.0-only
const HALF_PI: f32 = 1.5707963267948966;
const QUARTER_PI: f32 = 0.7853981633974483;
const TAN_THREE_EIGHTHS_PI: f32 = 2.414213562373095;
const TAN_EIGHTH_PI: f32 = 0.4142135623730950;

// https://www.netlib.org/cephes/
fn precise_atan(value: f32) -> f32 {
    let magnitude = abs(value);
    var offset = 0.0;
    var x = magnitude;
    if (magnitude > TAN_THREE_EIGHTHS_PI) {
        offset = HALF_PI;
        x = -1.0 / magnitude;
    } else if (magnitude > TAN_EIGHTH_PI) {
        offset = QUARTER_PI;
        x = (magnitude - 1.0) / (magnitude + 1.0);
    }
    let z = x * x;
    let reduced = (((8.05374449538e-2 * z - 1.38776856032e-1) * z + 1.99777106478e-1) * z - 3.33329491539e-1) * z * x + x;
    return sign(value) * (offset + reduced);
}

fn precise_atan2(y: f32, x: f32) -> f32 {
    if (x == 0.0) {
        if (y == 0.0) {
            return 0.0;
        }
        return sign(y) * HALF_PI;
    }
    let base = precise_atan(y / x);
    if (x > 0.0) {
        return base;
    }
    if (y < 0.0) {
        return base - 2.0 * HALF_PI;
    }
    return base + 2.0 * HALF_PI;
}

fn precise_asin(value: f32) -> f32 {
    return precise_atan2(value, sqrt(max(1.0 - value * value, 0.0)));
}

// https://www.netlib.org/cephes/
fn precise_sin_cos_degrees(degrees: f32) -> vec2<f32> {
    let quadrant = round(degrees / 90.0);
    let r = radians(degrees - 90.0 * quadrant);
    let z = r * r;
    let s = r + r * z * ((-1.9515295891e-4 * z + 8.3321608736e-3) * z - 1.6666654611e-1);
    let c = 1.0 - 0.5 * z + z * z * ((2.443315711809948e-5 * z - 1.388731625493765e-3) * z + 4.166664568298827e-2);
    let turn = i32(quadrant) & 3;
    switch turn {
        case 0: { return vec2<f32>(s, c); }
        case 1: { return vec2<f32>(c, -s); }
        case 2: { return vec2<f32>(-s, -c); }
        default: { return vec2<f32>(-c, s); }
    }
}

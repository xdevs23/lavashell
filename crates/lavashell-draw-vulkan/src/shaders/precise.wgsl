// SPDX-License-Identifier: GPL-3.0-only
const HALF_PI: f32 = 1.5707963267948966;
const QUARTER_PI: f32 = 0.7853981633974483;
const TAN_THREE_EIGHTHS_PI: f32 = 2.414213562373095;
const TAN_EIGHTH_PI: f32 = 0.4142135623730950;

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
    let series = -1.0 / 3.0 + z * (1.0 / 5.0 + z * (-1.0 / 7.0 + z * (1.0 / 9.0 + z * (-1.0 / 11.0 + z * (1.0 / 13.0 + z * (-1.0 / 15.0 + z * (1.0 / 17.0)))))));
    let reduced = x + x * z * series;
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

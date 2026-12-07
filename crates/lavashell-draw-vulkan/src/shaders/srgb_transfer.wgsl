// SPDX-License-Identifier: GPL-3.0-only

// https://www.w3.org/TR/css-color-4/#color-conversion-code
fn srgb_to_linear(encoded: f32) -> f32 {
    if (encoded <= 0.04045) {
        return encoded / 12.92;
    }
    return pow((encoded + 0.055) / 1.055, 2.4);
}

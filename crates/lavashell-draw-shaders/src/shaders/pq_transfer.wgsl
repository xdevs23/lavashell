// SPDX-License-Identifier: GPL-3.0-only

// https://www.itu.int/rec/R-REC-BT.2100
fn pq_to_linear(encoded: f32) -> f32 {
    let powered = pow(clamp(encoded, 0.0, 1.0), 1.0 / PQ_M2);
    let luminance = pow(max(powered - PQ_C1, 0.0) / (PQ_C2 - PQ_C3 * powered), 1.0 / PQ_M1);
    return luminance * PQ_PEAK_IN_WORKING_UNITS;
}

// https://www.itu.int/rec/R-REC-BT.2100
fn linear_to_pq(linear: f32) -> f32 {
    let luminance = clamp(linear / PQ_PEAK_IN_WORKING_UNITS, 0.0, 1.0);
    let powered = pow(luminance, PQ_M1);
    return pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2);
}

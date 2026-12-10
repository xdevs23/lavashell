// SPDX-License-Identifier: GPL-3.0-only

// https://www.itu.int/pub/R-REP-BT.2408
pub const HDR_REFERENCE_WHITE_NITS: f64 = 203.0;

// https://www.itu.int/rec/R-REC-BT.2100
const PQ_PEAK_NITS: f64 = 10_000.0;
pub const PQ_PEAK_IN_WORKING_UNITS: f64 = PQ_PEAK_NITS / HDR_REFERENCE_WHITE_NITS;
pub const PQ_M1: f64 = 2610.0 / 16384.0;
pub const PQ_M2: f64 = (2523.0 / 4096.0) * 128.0;
pub const PQ_C1: f64 = 3424.0 / 4096.0;
pub const PQ_C2: f64 = (2413.0 / 4096.0) * 32.0;
pub const PQ_C3: f64 = (2392.0 / 4096.0) * 32.0;

// https://www.itu.int/rec/R-REC-BT.2100
#[must_use]
pub(crate) fn pq_to_linear(encoded: f64) -> f64 {
    let powered = libm::pow(encoded.clamp(0.0, 1.0), 1.0 / PQ_M2);
    let luminance = libm::pow(
        (powered - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * powered),
        1.0 / PQ_M1,
    );
    luminance * PQ_PEAK_IN_WORKING_UNITS
}

// https://www.itu.int/rec/R-REC-BT.2100
#[must_use]
pub(crate) fn linear_to_pq(working_linear: f64) -> f64 {
    let luminance = (working_linear / PQ_PEAK_IN_WORKING_UNITS).clamp(0.0, 1.0);
    let powered = libm::pow(luminance, PQ_M1);
    libm::pow((PQ_C1 + PQ_C2 * powered) / (1.0 + PQ_C3 * powered), PQ_M2)
}

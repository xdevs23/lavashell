// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use lavashell_core::prelude::Color;
use lavashell_draw::WorkingPixel;

pub const BINARY16_ROUNDING_BELOW_TWO: f64 = 1.0 / 2048.0;

pub fn premultiplied(color: Color, coverage: f64) -> Result<WorkingPixel, TestError> {
    let [r, g, b, a] = crate::bridge::working_color(color)?
        .to_premultiplied()
        .channels();
    Ok(WorkingPixel::new(
        [r, g, b, a].map(|channel| channel * coverage),
    )?)
}

#[must_use]
pub fn within_binary16_rounding(actual: WorkingPixel, expected: WorkingPixel) -> bool {
    (actual.channels().into_iter())
        .zip(expected.channels())
        .all(|(actual, expected)| (actual - expected).abs() <= BINARY16_ROUNDING_BELOW_TWO)
}

pub fn assert_near(actual: WorkingPixel, expected: WorkingPixel) {
    let close = within_binary16_rounding(actual, expected);
    assert!(close, "{actual:?} != {expected:?}");
}

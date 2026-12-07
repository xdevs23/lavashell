// SPDX-License-Identifier: GPL-3.0-only
use super::code_thresholds::CodeThresholds;
use super::{dither_cell, dithered_channel, eight_bit_code, encode_transfer};
use lavashell_draw::{TransferFunction, ordered_dither_offsets};
use std::sync::LazyLock;

static SRGB_CODES: LazyLock<Result<DitheredSrgbCodes, f64>> =
    LazyLock::new(DitheredSrgbCodes::bisected);

#[derive(Debug)]
pub(crate) struct DitheredSrgbCodes {
    rows: Vec<Vec<CodeThresholds>>,
}

impl DitheredSrgbCodes {
    pub(crate) fn get() -> Result<&'static Self, f64> {
        SRGB_CODES.as_ref().map_err(|&value| value)
    }

    fn bisected() -> Result<Self, f64> {
        let rows = (ordered_dither_offsets().iter())
            .map(|row| {
                (row.iter())
                    .map(|&offset| CodeThresholds::bisected(|linear| exact_code(linear, offset)))
                    .collect()
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { rows })
    }

    pub(crate) fn code(&self, linear: f64, x: u32, y: u32) -> Option<u8> {
        let cell = self.rows.get(dither_cell(y))?.get(dither_cell(x))?;
        cell.code(linear)
    }
}

fn exact_code(linear: f64, offset: f64) -> Option<u8> {
    let encoded = encode_transfer(TransferFunction::Srgb, linear);
    eight_bit_code(dithered_channel(encoded, offset / f64::from(u8::MAX)))
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
const SIGN_BIT: u64 = 1 << 63;

#[derive(Debug)]
pub(super) struct CodeThresholds {
    pub(super) lowest: u8,
    pub(super) thresholds: Vec<f64>,
}

impl CodeThresholds {
    pub(super) fn bisected(code_of: impl Fn(f64) -> Option<u8>) -> Result<Self, f64> {
        let coded = |value: f64| code_of(value).ok_or(value);
        let lowest = coded(f64::NEG_INFINITY)?;
        let highest = coded(f64::INFINITY)?;
        let mut below = ordered_key(f64::NEG_INFINITY);
        let mut thresholds = Vec::new();
        for reached in lowest..highest {
            let (mut low, mut high) = (below, ordered_key(f64::INFINITY));
            while high - low > 1 {
                let middle = low + (high - low) / 2;
                if coded(value_of_key(middle))? > reached {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            thresholds.push(value_of_key(high));
            below = low;
        }
        Ok(Self { lowest, thresholds })
    }

    pub(super) fn code(&self, value: f64) -> Option<u8> {
        if value.is_nan() {
            return None;
        }
        let passed =
            (self.thresholds).partition_point(|threshold| threshold.total_cmp(&value).is_le());
        u8::try_from(passed).ok()?.checked_add(self.lowest)
    }
}

fn ordered_key(value: f64) -> u64 {
    let bits = value.to_bits();
    if bits & SIGN_BIT == 0 {
        bits | SIGN_BIT
    } else {
        !bits
    }
}

fn value_of_key(key: u64) -> f64 {
    f64::from_bits(if key & SIGN_BIT == 0 {
        !key
    } else {
        key & !SIGN_BIT
    })
}

#[cfg(test)]
mod tests;

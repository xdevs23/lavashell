// SPDX-License-Identifier: GPL-3.0-only
use super::Side;
use lavashell_draw_gpu::CostTable;
use std::num::TryFromIntError;
use std::time::Duration;

const MINIMUM_OBSERVATIONS: usize = 2;
const MEDIAN_SE_PER_MAD_MILLIS: u128 = 1858;
const HALF_WIDTH_STANDARD_ERRORS: u128 = 2;
const SQRT_MILLIS_FACTOR: u128 = 1_000_000;

#[derive(Default)]
pub(super) struct ClearStats {
    samples: Vec<u128>,
}

#[derive(Default)]
pub(super) struct QuadStats {
    pending_split: u128,
    pending_full: u128,
    pending_splits: u8,
    pending_fulls: u8,
    split_sums: Vec<u128>,
    full_sums: Vec<u128>,
    diff_sums: Vec<i128>,
}

fn unsigned_median(values: &[u128]) -> Option<u128> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    Some(if sorted.len().is_multiple_of(2) {
        u128::midpoint(sorted[mid - 1], sorted[mid])
    } else {
        sorted[mid]
    })
}

fn signed_median(values: &[i128]) -> Option<i128> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    Some(if sorted.len().is_multiple_of(2) {
        i128::midpoint(sorted[mid - 1], sorted[mid])
    } else {
        sorted[mid]
    })
}

fn unsigned_median_and_mad(values: &[u128]) -> Option<(u128, u128)> {
    let median = unsigned_median(values)?;
    let deviations: Vec<_> = values.iter().map(|&value| value.abs_diff(median)).collect();
    let mad = unsigned_median(&deviations)?;
    Some((median, mad))
}

fn signed_median_and_mad(values: &[i128]) -> Option<(i128, u128)> {
    let median = signed_median(values)?;
    let deviations: Vec<_> = values.iter().map(|&value| value.abs_diff(median)).collect();
    let mad = unsigned_median(&deviations)?;
    Some((median, mad))
}

fn mad_within_threshold(mad: u128, count: usize, scale: u128) -> bool {
    if mad == 0 {
        return true;
    }
    if scale == 0 {
        return false;
    }
    let Ok(count) = u128::try_from(count) else {
        return false;
    };
    let sqrt_count_millis = count.saturating_mul(SQRT_MILLIS_FACTOR).isqrt();
    let lhs_factor = HALF_WIDTH_STANDARD_ERRORS * MEDIAN_SE_PER_MAD_MILLIS * 100;
    let Some(lhs) = lhs_factor.checked_mul(mad) else {
        return false;
    };
    let rhs = CostTable::COST_SAVINGS_PERCENT
        .checked_mul(scale)
        .and_then(|value| value.checked_mul(sqrt_count_millis));
    rhs.is_none_or(|limit| lhs <= limit)
}

pub(super) fn median_duration(samples: &[Duration]) -> Result<Option<Duration>, TryFromIntError> {
    let nanos: Vec<_> = samples.iter().map(Duration::as_nanos).collect();
    match unsigned_median(&nanos) {
        Some(median) => Ok(Some(Duration::from_nanos(u64::try_from(median)?))),
        None => Ok(None),
    }
}

impl ClearStats {
    pub(super) fn record(&mut self, time: Duration) {
        self.samples.push(time.as_nanos());
    }

    pub(super) fn is_converged(&self, floor_scale: Duration) -> bool {
        if self.samples.len() < MINIMUM_OBSERVATIONS {
            return false;
        }
        let Some((median, mad)) = unsigned_median_and_mad(&self.samples) else {
            return false;
        };
        let scale = median.max(floor_scale.as_nanos());
        mad_within_threshold(mad, self.samples.len(), scale)
    }

    pub(super) fn median_nanos(&self) -> Option<u128> {
        unsigned_median(&self.samples)
    }
}

impl QuadStats {
    pub(super) fn record(&mut self, side: Side, time: Duration) -> Result<(), TryFromIntError> {
        let nanos = time.as_nanos();
        match side {
            Side::Split => {
                self.pending_split += nanos;
                self.pending_splits += 1;
            }
            Side::Full => {
                self.pending_full += nanos;
                self.pending_fulls += 1;
            }
        }
        if self.pending_splits == 2 && self.pending_fulls == 2 {
            let split = self.pending_split;
            let full = self.pending_full;
            self.pending_split = 0;
            self.pending_full = 0;
            self.pending_splits = 0;
            self.pending_fulls = 0;
            self.split_sums.push(split);
            self.full_sums.push(full);
            self.diff_sums
                .push(i128::try_from(split)? - i128::try_from(full)?);
        }
        Ok(())
    }

    pub(super) fn is_converged(&self) -> bool {
        let quads = self.diff_sums.len();
        if quads < MINIMUM_OBSERVATIONS {
            return false;
        }
        let Some((split_median, split_mad)) = unsigned_median_and_mad(&self.split_sums) else {
            return false;
        };
        let Some((full_median, full_mad)) = unsigned_median_and_mad(&self.full_sums) else {
            return false;
        };
        let Some((_diff_median, diff_mad)) = signed_median_and_mad(&self.diff_sums) else {
            return false;
        };
        let scale = split_median.max(full_median);
        if scale == 0 {
            return false;
        }
        mad_within_threshold(diff_mad, quads, scale)
            && mad_within_threshold(split_mad, quads, scale)
            && mad_within_threshold(full_mad, quads, scale)
    }

    pub(super) fn median_double_nanos(&self, side: Side) -> Option<u128> {
        let sums = match side {
            Side::Split => &self.split_sums,
            Side::Full => &self.full_sums,
        };
        unsigned_median(sums)
    }

    pub(super) fn median_double_diff(&self) -> Option<i128> {
        signed_median(&self.diff_sums)
    }
}

#[cfg(test)]
mod tests;

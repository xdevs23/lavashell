// SPDX-License-Identifier: GPL-3.0-only
use super::transfer::linear_to_pq;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneMapping {
    target_peak: f64,
    e_source: f64,
    max_lum: f64,
    knee: f64,
}

// https://www.itu.int/pub/R-REP-BT.2390
impl ToneMapping {
    #[must_use]
    pub(crate) fn between(source_peak: f64, target_peak: f64) -> Option<Self> {
        if !(source_peak.is_finite()
            && target_peak.is_finite()
            && target_peak > 0.0
            && source_peak > target_peak)
        {
            return None;
        }
        let e_source = linear_to_pq(source_peak);
        let e_target = linear_to_pq(target_peak);
        if !(e_source > e_target && e_target > 0.0) {
            return None;
        }
        let max_lum = e_target / e_source;
        let knee = (1.5 * max_lum - 0.5).max(0.0);
        Some(Self {
            target_peak,
            e_source,
            max_lum,
            knee,
        })
    }

    #[must_use]
    pub const fn target_peak(self) -> f64 {
        self.target_peak
    }

    #[must_use]
    pub const fn pq_source_peak(self) -> f64 {
        self.e_source
    }

    #[must_use]
    pub const fn normalized_target_peak(self) -> f64 {
        self.max_lum
    }

    #[must_use]
    pub const fn knee_start(self) -> f64 {
        self.knee
    }
}

#[cfg(test)]
mod tests;

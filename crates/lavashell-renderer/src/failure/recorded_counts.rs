// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawFailure, Failures};

pub(crate) fn count_recorded(failures: &Failures, failure: DrawFailure) -> u64 {
    (failures.0.borrow().since_start)
        .get(&failure)
        .copied()
        .unwrap_or_default()
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::{DrawFailure, Painter};

impl Painter {
    #[must_use]
    pub fn recorded_failures(&self, failure: DrawFailure) -> u64 {
        self.failures.count(failure)
    }
}

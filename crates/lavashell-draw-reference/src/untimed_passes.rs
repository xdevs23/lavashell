// SPDX-License-Identifier: GPL-3.0-only
use crate::REFERENCE_BACKEND_NAME;
use lavashell_draw::UntimedPasses;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
#[error("the CPU draws the passes, and a CPU records no GPU timestamps")]
struct CpuWithoutGpuTimestamps;

impl NamesNextStep for CpuWithoutGpuTimestamps {
    fn next_step(&self) -> NextStep {
        NextStep::UseSupportingPlatform
    }
}

pub(crate) fn drawn_on_the_cpu() -> UntimedPasses {
    UntimedPasses::DeviceWithoutTimestamps {
        backend: REFERENCE_BACKEND_NAME,
        cause: Arc::new(ErasedFailure::of(CpuWithoutGpuTimestamps)),
    }
}

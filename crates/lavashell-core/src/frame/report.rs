// SPDX-License-Identifier: GPL-3.0-only

use lavashell_enum_values::flag_set;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum FrameStage {
    Submitted,
    Presented,
    Discarded,
}

flag_set!(
    pub enum PresentationFlag in PresentationFlags {
        Vsync,
        HardwareClock,
        HardwareCompletion,
        ZeroCopy,
    }
    pub(crate) const ALL;
);

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub uncached_leaves: u64,
    pub skipped_leaves: u64,
    pub cache_bytes: usize,
    pub damaged_pixels: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuFrameTime {
    pub sequence: u64,
    pub elapsed: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;
    use lavashell_enum_values::FlagSet;

    #[test]
    fn a_flag_set_of_one_flag_contains_only_that_flag() {
        for flag in PresentationFlag::ALL {
            let flags = PresentationFlags::new([flag]);
            for other in PresentationFlag::ALL {
                assert_eq!(flags.contains(other), other == flag);
            }
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::programs::Brushing;
use lavashell_draw::{BlendMode, BlurEdgeMode, PixelRange};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DrawRun {
    pub(crate) brushing: Brushing,
    pub(crate) mode: BlendMode,
    pub(crate) route: BlendRoute,
    pub(crate) instances: Range<u32>,
    pub(crate) reads: Option<PixelRange>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlurJob {
    pub(crate) read: PixelRange,
    pub(crate) levels: usize,
    pub(crate) edge: BlurEdgeMode,
    pub(crate) radius: u32,
    pub(crate) kernel_at: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PassClear {
    pub(crate) color: [f32; 4],
    pub(crate) range: PixelRange,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Geometry {
        target: usize,
        clear: Option<PassClear>,
        runs: Vec<DrawRun>,
    },
    Backdrop {
        target: usize,
        written: PixelRange,
        blur: BlurJob,
        run: DrawRun,
    },
    Composite {
        source: usize,
        destination: usize,
        bounds: PixelRange,
        blur: Option<BlurJob>,
        run: DrawRun,
    },
}

impl BlurJob {
    pub(crate) const fn passes(&self) -> usize {
        3 * self.levels + 2
    }
}

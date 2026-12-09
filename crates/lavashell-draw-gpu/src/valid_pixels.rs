// SPDX-License-Identifier: GPL-3.0-only
use crate::pixel_ranges::{covers_no_pixels, overlap};
use lavashell_draw::PixelRange;

pub struct ValidPixels {
    targets: Vec<Option<PixelRange>>,
}

#[derive(Debug, PartialEq)]
pub struct CopiedStart {
    pub cleared: Option<PixelRange>,
    pub copied: Option<PixelRange>,
}

impl ValidPixels {
    #[must_use]
    pub fn none(targets: usize) -> Self {
        Self {
            targets: vec![None; targets],
        }
    }

    #[must_use]
    pub fn of(&self, target: usize) -> Option<&PixelRange> {
        self.targets[target].as_ref()
    }

    #[must_use]
    pub fn within(&self, target: usize, read: &PixelRange) -> Option<PixelRange> {
        (self.of(target))
            .map(|valid| overlap(valid, read))
            .filter(|seen| !covers_no_pixels(seen))
    }

    pub fn start(&mut self, target: usize, written: &PixelRange) {
        self.targets[target] = Some(written.clone());
    }

    pub fn start_from_copy(
        &mut self,
        source: usize,
        target: usize,
        range: &PixelRange,
    ) -> CopiedStart {
        let copied = self.within(source, range);
        let cleared = (copied.as_ref() != Some(range)).then(|| range.clone());
        self.start(target, range);
        CopiedStart { cleared, copied }
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::{is_empty, overlap};
use lavashell_draw::PixelRange;

pub(crate) struct ValidPixels {
    targets: Vec<Option<PixelRange>>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct CopiedStart {
    pub(crate) cleared: Option<PixelRange>,
    pub(crate) copied: Option<PixelRange>,
}

impl ValidPixels {
    pub(crate) fn none(targets: usize) -> Self {
        Self {
            targets: vec![None; targets],
        }
    }

    pub(crate) fn of(&self, target: usize) -> Option<&PixelRange> {
        self.targets[target].as_ref()
    }

    pub(crate) fn within(&self, target: usize, read: &PixelRange) -> Option<PixelRange> {
        (self.of(target))
            .map(|valid| overlap(valid, read))
            .filter(|seen| !is_empty(seen))
    }

    pub(crate) fn start(&mut self, target: usize, written: &PixelRange) {
        self.targets[target] = Some(written.clone());
    }

    pub(crate) fn start_from_copy(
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

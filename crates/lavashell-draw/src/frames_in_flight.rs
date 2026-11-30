// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FramesInFlight {
    drawing: u64,
    first_unfinished: u64,
}

impl FramesInFlight {
    pub fn new(drawing: u64, first_unfinished: u64) -> Result<Self, DrawError> {
        if first_unfinished > drawing {
            return Err(DrawError::UnfinishedFrameAfterTheDrawnOne {
                drawing,
                first_unfinished,
            });
        }
        Ok(Self {
            drawing,
            first_unfinished,
        })
    }

    #[must_use]
    pub const fn drawing(self) -> u64 {
        self.drawing
    }

    #[must_use]
    pub const fn first_unfinished(self) -> u64 {
        self.first_unfinished
    }

    #[must_use]
    pub const fn may_still_read(self, last_used: u64) -> bool {
        last_used >= self.first_unfinished
    }
}

#[cfg(test)]
mod tests;

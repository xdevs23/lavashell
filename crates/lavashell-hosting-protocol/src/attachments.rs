// SPDX-License-Identifier: GPL-3.0-only

use crate::AttachmentIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AttachmentSequence {
    next: Option<AttachmentIndex>,
}

impl AttachmentSequence {
    pub(crate) const fn new() -> Self {
        Self {
            next: Some(AttachmentIndex(0)),
        }
    }

    pub(crate) fn after(
        self,
        attachments: impl IntoIterator<Item = AttachmentIndex>,
    ) -> Result<Self, AttachmentOutOfOrder> {
        attachments.into_iter().try_fold(self, Self::after_one)
    }

    fn after_one(self, found: AttachmentIndex) -> Result<Self, AttachmentOutOfOrder> {
        match self.next {
            Some(expected) if expected == found => Ok(Self {
                next: found.0.checked_add(1).map(AttachmentIndex),
            }),
            Some(expected) => Err(AttachmentOutOfOrder::NotNext { expected, found }),
            None => Err(AttachmentOutOfOrder::AfterLastIndex { found }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentOutOfOrder {
    #[error("attachment {} arrived while attachment {} comes next", found.0, expected.0)]
    NotNext {
        expected: AttachmentIndex,
        found: AttachmentIndex,
    },
    #[error("attachment {} arrived after the last attachment index was taken", found.0)]
    AfterLastIndex { found: AttachmentIndex },
}

#[cfg(test)]
mod tests;

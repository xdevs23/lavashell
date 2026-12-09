// SPDX-License-Identifier: GPL-3.0-only
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputConnectionId(u64);

impl InputConnectionId {
    pub(crate) fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

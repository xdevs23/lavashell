// SPDX-License-Identifier: GPL-3.0-only
use crate::UniqueId;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExternalImageId(UniqueId);

impl ExternalImageId {
    #[must_use]
    pub fn unique() -> Self {
        Self(UniqueId::new())
    }
}

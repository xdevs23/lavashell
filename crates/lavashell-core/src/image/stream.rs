// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::PixelSize;
use crate::unique_id::UniqueId;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct StreamId(UniqueId);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamImage {
    pub stream: StreamId,
    pub generation: u64,
    pub size: PixelSize,
}

// SPDX-License-Identifier: GPL-3.0-only
use super::path_tiles::{PathTiles, bin_segments_into_tiles};
use crate::error::GpuDrawError;
use lavashell_draw::{FlatSegment, PathShape};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Default)]
pub struct PathTileCache {
    binned: HashMap<ExactSegments, CachedTiles>,
}

struct ExactSegments(Arc<[FlatSegment]>);

struct CachedTiles {
    tiles: Arc<PathTiles>,
    used: bool,
}

impl PathTileCache {
    pub(super) fn tiles_of(&mut self, path: &PathShape) -> Result<Arc<PathTiles>, GpuDrawError> {
        let segments = ExactSegments(Arc::clone(path.shared_segments()));
        let cached = match self.binned.entry(segments) {
            Entry::Occupied(binned) => binned.into_mut(),
            Entry::Vacant(unbinned) => unbinned.insert(CachedTiles {
                tiles: Arc::new(bin_segments_into_tiles(path.segments(), path.bounds())?),
                used: false,
            }),
        };
        cached.used = true;
        Ok(Arc::clone(&cached.tiles))
    }

    pub(super) fn forget_unused(&mut self) {
        (self.binned).retain(|_, cached| std::mem::take(&mut cached.used));
    }
}

impl ExactSegments {
    fn coordinate_bits(&self) -> impl Iterator<Item = u64> + '_ {
        (self.0.iter())
            .flat_map(|segment| [segment.start(), segment.end()])
            .flatten()
            .map(f64::to_bits)
    }
}

impl PartialEq for ExactSegments {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.coordinate_bits().eq(other.coordinate_bits())
    }
}

impl Eq for ExactSegments {}

impl Hash for ExactSegments {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.0.len());
        for bits in self.coordinate_bits() {
            state.write_u64(bits);
        }
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use crate::Painter;
use crate::bridge::LeafPlacement;
use crate::text::DestinationOpacity;
use lavashell_core::frame::RenderStats;
use lavashell_core::scene::tree::{NodeKey, PacketGeneration};
use lavashell_core::surface::SurfaceId;
use lavashell_draw::RetainedLeaf;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketCaching {
    Enabled,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RecordedScale {
    Any,
    PixelsPerDp(f64),
}

impl RecordedScale {
    fn fits(self, pixels_per_dp: f64) -> bool {
        match self {
            Self::Any => true,
            Self::PixelsPerDp(recorded) => recorded.to_bits() == pixels_per_dp.to_bits(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RecordedFor {
    pub scale: RecordedScale,
    pub below: DestinationOpacity,
}

impl RecordedFor {
    fn fits(self, placement: LeafPlacement) -> bool {
        self.below == placement.below && self.scale.fits(placement.pixels_per_dp)
    }
}

struct CachedLeaf {
    generation: PacketGeneration,
    recorded_for: RecordedFor,
    leaf: RetainedLeaf,
}

pub(crate) struct PacketCache {
    leaves: HashMap<SurfaceId, HashMap<NodeKey, CachedLeaf>>,
    caching: PacketCaching,
    pub stats: RenderStats,
}

impl PacketCache {
    pub fn new() -> Self {
        Self {
            leaves: HashMap::new(),
            caching: PacketCaching::Enabled,
            stats: RenderStats::default(),
        }
    }

    pub fn leaf(
        &mut self,
        surface: SurfaceId,
        key: NodeKey,
        generation: &PacketGeneration,
        placement: LeafPlacement,
    ) -> Option<RetainedLeaf> {
        let cached = (self.leaves.get(&surface))
            .and_then(|leaves| leaves.get(&key))
            .filter(|cached| {
                cached.generation == *generation && cached.recorded_for.fits(placement)
            });
        if let Some(cached) = cached {
            self.stats.cache_hits += 1;
            Some(cached.leaf.clone())
        } else {
            self.stats.cache_misses += 1;
            None
        }
    }

    pub fn keep(
        &mut self,
        surface: SurfaceId,
        key: NodeKey,
        generation: PacketGeneration,
        recorded_for: RecordedFor,
        leaf: RetainedLeaf,
    ) {
        if self.caching == PacketCaching::Disabled {
            return;
        }
        let cached = CachedLeaf {
            generation,
            recorded_for,
            leaf,
        };
        let leaves = self.leaves.entry(surface).or_default();
        let _replaced_leaf = leaves.insert(key, cached);
    }

    pub fn retain_shown(&mut self, surface: SurfaceId, shown: &HashSet<NodeKey>) {
        if let Some(leaves) = self.leaves.get_mut(&surface) {
            leaves.retain(|key, _| shown.contains(key));
        }
    }

    pub fn set_caching(&mut self, caching: PacketCaching) {
        self.caching = caching;
        if caching == PacketCaching::Disabled {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.leaves.clear();
    }

    pub fn forget_surface(&mut self, surface: SurfaceId) {
        let _forgotten_leaves = self.leaves.remove(&surface);
    }
}

impl Painter {
    #[must_use]
    pub fn render_stats(&self) -> RenderStats {
        self.packet_cache.stats
    }

    pub fn clear_packet_cache(&mut self) {
        self.packet_cache.clear();
    }

    pub fn set_packet_caching(&mut self, caching: PacketCaching) {
        self.packet_cache.set_caching(caching);
    }
}

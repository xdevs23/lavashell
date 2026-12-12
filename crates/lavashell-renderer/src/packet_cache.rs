// SPDX-License-Identifier: GPL-3.0-only
use crate::Painter;
use crate::bridge::LeafPlacement;
use lavashell_core::frame::RenderStats;
use lavashell_core::scene::tree::{ContentGeneration, InnerCommands, NodeKey, OuterRigidTransform};
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{ResidentLeafId, RetainedLeaf};
use std::collections::HashMap;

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
    fn fits(self, placement: LeafPlacement) -> bool {
        match self {
            Self::Any => true,
            Self::PixelsPerDp(recorded) => scales_match(recorded, placement.pixels_per_dp),
        }
    }
}

const SCALE_MATCH_RELATIVE_TOLERANCE: f64 = 4.0 * f64::EPSILON;

fn scales_match(recorded: f64, current: f64) -> bool {
    recorded.is_finite()
        && current.is_finite()
        && (recorded - current).abs()
            <= recorded.abs().max(current.abs()) * SCALE_MATCH_RELATIVE_TOLERANCE
}

pub(crate) enum CacheKey<'a> {
    WholeLeaf(ContentGeneration),
    InnerCommands {
        generation: ContentGeneration,
        outer: OuterRigidTransform<'a>,
    },
}

enum CachedContent {
    WholeLeaf(ContentGeneration),
    InnerCommands {
        generation: ContentGeneration,
        inner: InnerCommands,
    },
}

impl CachedContent {
    fn from_key(key: CacheKey<'_>) -> Self {
        match key {
            CacheKey::WholeLeaf(generation) => Self::WholeLeaf(generation),
            CacheKey::InnerCommands { generation, outer } => Self::InnerCommands {
                generation,
                inner: outer.owned_commands(),
            },
        }
    }

    fn matches(&self, wanted: &CacheKey<'_>) -> bool {
        match (self, wanted) {
            (Self::WholeLeaf(cached), CacheKey::WholeLeaf(wanted)) => cached == wanted,
            (
                Self::InnerCommands {
                    generation: cached_generation,
                    inner: cached_inner,
                },
                CacheKey::InnerCommands { generation, outer },
            ) => cached_generation == generation || cached_inner.commands() == outer.commands(),
            (Self::WholeLeaf(_), CacheKey::InnerCommands { .. })
            | (Self::InnerCommands { .. }, CacheKey::WholeLeaf(_)) => false,
        }
    }

    fn update_from(&mut self, wanted: &CacheKey<'_>) {
        if let (
            Self::InnerCommands {
                generation: cached_generation,
                inner: cached_inner,
            },
            CacheKey::InnerCommands { generation, outer },
        ) = (self, wanted)
            && cached_generation != generation
        {
            *cached_generation = generation.clone();
            *cached_inner = outer.owned_commands();
        }
    }
}

struct CachedLeaf {
    content: CachedContent,
    recorded_scale: RecordedScale,
    leaf: RetainedLeaf,
}

pub(crate) struct PacketCache {
    leaves: HashMap<SurfaceId, HashMap<NodeKey, CachedLeaf>>,
    caching: PacketCaching,
    pub stats: RenderStats,
}

pub(crate) struct SurfacePacketCache<'a> {
    leaves: &'a mut HashMap<NodeKey, CachedLeaf>,
    caching: PacketCaching,
    pub stats: &'a mut RenderStats,
}

impl SurfacePacketCache<'_> {
    pub fn is_enabled(&self) -> bool {
        self.caching == PacketCaching::Enabled
    }

    pub fn leaf(
        &mut self,
        key: NodeKey,
        wanted: &CacheKey<'_>,
        placement: LeafPlacement,
    ) -> Option<RetainedLeaf> {
        let cached = self.leaves.get_mut(&key).filter(|cached| {
            cached.content.matches(wanted) && cached.recorded_scale.fits(placement)
        });
        if let Some(cached) = cached {
            cached.content.update_from(wanted);
            self.stats.cache_hits += 1;
            Some(cached.leaf.clone())
        } else {
            self.stats.cache_misses += 1;
            None
        }
    }

    pub fn resident_id(&self, key: NodeKey) -> Option<ResidentLeafId> {
        self.leaves
            .get(&key)
            .map(|cached| cached.leaf.resident_id().clone())
    }

    pub fn keep(
        &mut self,
        key: NodeKey,
        content: CacheKey<'_>,
        recorded_scale: RecordedScale,
        leaf: RetainedLeaf,
    ) {
        if self.caching == PacketCaching::Disabled {
            return;
        }
        let cached = CachedLeaf {
            content: CachedContent::from_key(content),
            recorded_scale,
            leaf,
        };
        drop(self.leaves.insert(key, cached));
    }

    pub fn retain_live(&mut self, mut is_live: impl FnMut(NodeKey) -> bool) {
        self.leaves.retain(|&key, _| is_live(key));
    }
}

impl PacketCache {
    pub fn new() -> Self {
        Self {
            leaves: HashMap::new(),
            caching: PacketCaching::Enabled,
            stats: RenderStats::default(),
        }
    }

    pub fn surface(&mut self, surface: SurfaceId) -> SurfacePacketCache<'_> {
        SurfacePacketCache {
            leaves: self.leaves.entry(surface).or_default(),
            caching: self.caching,
            stats: &mut self.stats,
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
        drop(self.leaves.remove(&surface));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;
    use lavashell_core::geometry::{Color, Point, Rect};
    use lavashell_core::scene::tree::{Packet, SceneNodeId, SceneTree};
    use lavashell_core::scene::{Affine, DrawCommand};
    use lavashell_core::units::{Dp, RadiansExt};
    use std::sync::Arc;

    fn split_packet(degrees: i32, color: Color) -> Result<Packet, TestError> {
        let fill = DrawCommand::Fill {
            shape: Rect::new(Dp::ZERO, Dp::ZERO, Dp::new(8.0), Dp::new(8.0)).into(),
            brush: color.into(),
        };
        let commands: Arc<[DrawCommand]> = Arc::from([
            DrawCommand::Save,
            DrawCommand::Transform(Affine::rotate_about(
                Point::new(Dp::new(4.0), Dp::new(4.0)),
                degrees.deg(),
            )),
            fill,
            DrawCommand::Restore,
        ]);
        Ok(Packet::new(commands)?)
    }

    #[test]
    fn recorded_scale_fits_within_rotation_tolerance_and_rejects_real_changes_and_non_finite() {
        for base in [1.0, 1.25, 2.625, 3.0] {
            let recorded = RecordedScale::PixelsPerDp(base);
            assert!(recorded.fits(LeafPlacement {
                pixels_per_dp: base,
            }));
            assert!(recorded.fits(LeafPlacement {
                pixels_per_dp: base + base * (2.0 * f64::EPSILON),
            }));
            assert!(recorded.fits(LeafPlacement {
                pixels_per_dp: base - base * (4.0 * f64::EPSILON),
            }));
            assert!(!recorded.fits(LeafPlacement {
                pixels_per_dp: base + base * (5.0 * f64::EPSILON),
            }));
            assert!(!recorded.fits(LeafPlacement {
                pixels_per_dp: base - base * (5.0 * f64::EPSILON),
            }));
        }
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!RecordedScale::PixelsPerDp(2.0).fits(LeafPlacement {
                pixels_per_dp: invalid,
            }));
            assert!(
                !RecordedScale::PixelsPerDp(invalid).fits(LeafPlacement { pixels_per_dp: 2.0 })
            );
            assert!(!RecordedScale::PixelsPerDp(invalid).fits(LeafPlacement {
                pixels_per_dp: invalid,
            }));
            assert!(RecordedScale::Any.fits(LeafPlacement {
                pixels_per_dp: invalid,
            }));
        }
    }

    #[test]
    fn inner_command_hit_replaces_cached_command_buffer() -> Result<(), TestError> {
        let first = split_packet(10, Color::WHITE)?;
        let second = split_packet(40, Color::WHITE)?;
        let first_commands = Arc::clone(first.commands());
        let retained = RetainedLeaf::record(|_| {})?;
        let surface = lavashell_test_fixtures::issued_surface_id(7)?;
        let key = NodeKey::new(SceneTree::ROOT, SceneNodeId(1));
        let placement = LeafPlacement { pixels_per_dp: 1.0 };
        let mut cache = PacketCache::new();
        let first_outer = first
            .outer_rigid_transform()
            .ok_or(TestError::Missing("first outer rigid transform"))?;
        let second_outer = second
            .outer_rigid_transform()
            .ok_or(TestError::Missing("second outer rigid transform"))?;
        cache.surface(surface).keep(
            key,
            CacheKey::InnerCommands {
                generation: first.generation(),
                outer: first_outer,
            },
            RecordedScale::Any,
            retained,
        );
        drop(first);
        assert_eq!(Arc::strong_count(&first_commands), 2);
        let hit = cache.surface(surface).leaf(
            key,
            &CacheKey::InnerCommands {
                generation: second.generation(),
                outer: second_outer,
            },
            placement,
        );
        assert!(hit.is_some());
        assert_eq!(Arc::strong_count(&first_commands), 1);
        Ok(())
    }

    #[test]
    fn inner_command_change_and_key_kind_switches_miss_the_cache() -> Result<(), TestError> {
        let first = split_packet(30, Color::WHITE)?;
        let changed = split_packet(30, Color::rgb(0x0010_2030))?;
        let whole = Packet::new(Arc::from([DrawCommand::Fill {
            shape: Rect::new(Dp::ZERO, Dp::ZERO, Dp::new(8.0), Dp::new(8.0)).into(),
            brush: Color::WHITE.into(),
        }]))?;
        let first_outer = first
            .outer_rigid_transform()
            .ok_or(TestError::Missing("first outer rigid transform"))?;
        let changed_outer = changed
            .outer_rigid_transform()
            .ok_or(TestError::Missing("changed outer rigid transform"))?;
        let retained = RetainedLeaf::record(|_| {})?;
        let surface = lavashell_test_fixtures::issued_surface_id(7)?;
        let key = NodeKey::new(SceneTree::ROOT, SceneNodeId(1));
        let placement = LeafPlacement { pixels_per_dp: 1.0 };
        let mut cache = PacketCache::new();

        cache.surface(surface).keep(
            key,
            CacheKey::InnerCommands {
                generation: first.generation(),
                outer: first_outer,
            },
            RecordedScale::Any,
            retained.clone(),
        );
        assert!(
            cache
                .surface(surface)
                .leaf(
                    key,
                    &CacheKey::InnerCommands {
                        generation: changed.generation(),
                        outer: changed_outer,
                    },
                    placement,
                )
                .is_none()
        );
        assert!(
            cache
                .surface(surface)
                .leaf(key, &CacheKey::WholeLeaf(whole.generation()), placement)
                .is_none()
        );

        cache.surface(surface).keep(
            key,
            CacheKey::WholeLeaf(whole.generation()),
            RecordedScale::Any,
            retained,
        );
        assert!(
            cache
                .surface(surface)
                .leaf(
                    key,
                    &CacheKey::InnerCommands {
                        generation: first.generation(),
                        outer: first_outer,
                    },
                    placement,
                )
                .is_none()
        );
        assert_eq!((cache.stats.cache_misses, cache.stats.cache_hits), (3, 0));
        Ok(())
    }

    #[test]
    fn retain_live_keeps_nodes_in_scene_tree_and_evicts_removed_nodes() -> Result<(), TestError> {
        let packet = Packet::new(Arc::from([DrawCommand::Fill {
            shape: Rect::new(Dp::ZERO, Dp::ZERO, Dp::new(8.0), Dp::new(8.0)).into(),
            brush: Color::WHITE.into(),
        }]))?;
        let retained = RetainedLeaf::record(|_| {})?;
        let surface = lavashell_test_fixtures::issued_surface_id(7)?;
        let placement = LeafPlacement { pixels_per_dp: 1.0 };
        let mut tree = SceneTree::default();
        let kept_id = SceneNodeId(1);
        let removed_id = SceneNodeId(2);
        let kept_key = NodeKey::new(SceneTree::ROOT, kept_id);
        let removed_key = NodeKey::new(SceneTree::ROOT, removed_id);
        tree.apply_change(
            SceneTree::ROOT,
            lavashell_core::scene::tree::Change::Insert {
                id: kept_id,
                parent: None,
                index: 0,
                node: lavashell_core::scene::tree::Node::Leaf(
                    lavashell_core::scene::tree::Content::Packet(packet.clone()),
                ),
            },
        )?;
        tree.apply_change(
            SceneTree::ROOT,
            lavashell_core::scene::tree::Change::Insert {
                id: removed_id,
                parent: None,
                index: 1,
                node: lavashell_core::scene::tree::Node::Leaf(
                    lavashell_core::scene::tree::Content::Packet(packet.clone()),
                ),
            },
        )?;

        let mut cache = PacketCache::new();
        cache.surface(surface).keep(
            kept_key,
            CacheKey::WholeLeaf(packet.generation()),
            RecordedScale::Any,
            retained.clone(),
        );
        cache.surface(surface).keep(
            removed_key,
            CacheKey::WholeLeaf(packet.generation()),
            RecordedScale::Any,
            retained,
        );

        tree.apply_change(
            SceneTree::ROOT,
            lavashell_core::scene::tree::Change::Remove { id: removed_id },
        )?;
        let snapshot = tree.snapshot();
        let presented = snapshot.at(std::time::Duration::ZERO);
        cache
            .surface(surface)
            .retain_live(|key| presented.contains_node(key));

        assert!(
            cache
                .surface(surface)
                .leaf(
                    kept_key,
                    &CacheKey::WholeLeaf(packet.generation()),
                    placement
                )
                .is_some()
        );
        assert!(
            cache
                .surface(surface)
                .leaf(
                    removed_key,
                    &CacheKey::WholeLeaf(packet.generation()),
                    placement,
                )
                .is_none()
        );
        Ok(())
    }
}

// SPDX-License-Identifier: GPL-3.0-only
mod placement;

use super::collected::Collected;
use super::crossing::Crossed;
use super::moving::MovingGroup;
use super::output::{GroupId, Painted};
use super::paint::{
    Above, Culling, Detached, Inherited, PaintingMove, PresentedLook, Reprojected, SharedPresence,
};
use super::scroll::ScrollGeometry;
use super::{PaintedHit, TextMeasurer, View, accessibility, paint, scroll_followers};
use crate::geometry::{Constraints, Point, Rect, Scale, Size};
use crate::reactive::Phase;
use crate::scene::Transform;
use crate::style::ContentColors;
use crate::ui::{NodeId, Part};
use crate::units::Dp;
use crate::view::component::{collect_descendants, collect_descendants_vec, index_of};
use crate::view::focus::{FocusSource, FocusedNode};
use crate::view::layout::{Layout, Measuring, ShownBounds, Visibility};
use lavashell_enum_values::FlagSet;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Retained {
    paintings: BTreeMap<NodeId, Painting>,
    layouts: BTreeMap<NodeId, Measured>,
}

#[derive(Clone)]
struct Measured {
    constraints: Constraints,
    reads: Vec<OutsideRead>,
    result: Size,
    nodes: Vec<(NodeId, Layout)>,
}

#[derive(Clone, Copy)]
enum OutsideRead {
    Size(NodeId, Size),
    NaturalWidth(NodeId, Dp),
}

#[derive(Clone, Copy)]
struct RetainedGeometry {
    index: usize,
    node: NodeId,
    rect: Rect,
    painted_group: Option<GroupId>,
    shown_bounds: Option<ShownBounds>,
}

struct Painting {
    tree_revision: Option<NonZeroU64>,
    layout_revision: u64,
    descendant_ids: Vec<NodeId>,
    component_descendants: Vec<usize>,
    key: PaintKey,
    items: Arc<[Painted]>,
    place: PaintingPlace,
    hits: Vec<PaintedHit>,
    moving: Vec<MovingGroup>,
    followers: Vec<scroll_followers::ScrollFollower>,
    above: Vec<Above>,
    flown: BTreeMap<NodeId, Detached>,
    geometry: Vec<RetainedGeometry>,
    fields: Vec<(NodeId, Scale)>,
    accessibility_geometry: Vec<(NodeId, accessibility::SemanticGeometry)>,
    scroll_geometry: Vec<(NodeId, ScrollGeometry)>,
    shared: Vec<SharedPresence>,
    holds_leaving_shared: bool,
    modal: bool,
    culled_outside: Option<Culling>,
}

impl Painting {
    pub(super) fn contains_descendant(&self, id: NodeId) -> bool {
        self.descendant_ids.binary_search(&id).is_ok()
    }
}

#[derive(PartialEq)]
struct InteractionKey {
    focused: Option<FocusedNode>,
    focus_source: Option<FocusSource>,
    pointers: Vec<PointerKey>,
    window_focused: bool,
    modal_root: Option<NodeId>,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct PointerKey {
    capture: Option<NodeId>,
    over: Option<NodeId>,
    hover_target: Option<NodeId>,
}

#[derive(PartialEq)]
struct PaintKey {
    look: Option<PresentedLook>,
    sizes: Vec<(NodeId, Size)>,
    hidden: Vec<NodeId>,
    selectable: Vec<NodeId>,
    interaction: InteractionKey,
    starts: Vec<(NodeId, Point)>,
    leaving: Vec<NodeId>,
    crossed: Vec<(NodeId, Crossed)>,
    content_colors: ContentColors,
    source: paint::Source,
    shown_grafts: Vec<(NodeId, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
struct PaintingPlace {
    placed: Transform,
    resting: Transform,
    laid_out: Point,
    viewport: Point,
}

impl PaintingPlace {
    fn moved_to(&self, place: &Self) -> PaintingMove {
        PaintingMove {
            moved: change_between(self.placed, place.placed),
            moved_at_rest: change_between(self.resting, place.resting),
            shift: Point::new(
                place.laid_out.x - self.laid_out.x,
                place.laid_out.y - self.laid_out.y,
            ),
        }
    }
}

fn change_between(from: Transform, to: Transform) -> Transform {
    if from == to {
        Transform::IDENTITY
    } else {
        to.then(from.inverse())
    }
}

impl Retained {
    pub fn remove(&mut self, ids: &BTreeSet<NodeId>) {
        self.forget_paintings_around(ids);
        self.layouts.retain(|key, layout| {
            !ids.contains(key) && !layout.nodes.iter().any(|(id, _)| ids.contains(id))
        });
    }

    pub fn forget_paintings_around(&mut self, ids: &BTreeSet<NodeId>) {
        if ids.is_empty() {
            return;
        }
        self.paintings.retain(|key, painting| {
            if ids.contains(key) {
                return false;
            }
            if ids.len() < painting.descendant_ids.len() {
                !ids.iter().any(|&id| painting.contains_descendant(id))
            } else {
                !painting.descendant_ids.iter().any(|id| ids.contains(id))
            }
        });
    }

    pub fn clear(&mut self) {
        self.paintings.clear();
        self.layouts.clear();
    }

    pub fn clear_paintings(&mut self) {
        self.paintings.clear();
    }

    pub fn forget_painting(&mut self, id: NodeId) {
        let _painting_of_an_offscreen_component = self.paintings.remove(&id);
    }

    fn remove_component(&mut self, id: NodeId) {
        let _painting_of_the_component = self.paintings.remove(&id);
        let _layout_of_the_component = self.layouts.remove(&id);
    }
}

impl<T: TextMeasurer> Measuring<'_, T> {
    pub(super) fn reuse_layout(
        &mut self,
        cache: &Retained,
        index: usize,
        constraints: Constraints,
    ) -> Option<Size> {
        let nodes = self.nodes;
        let mut indices = BTreeSet::new();
        collect_descendants(nodes, index, &mut indices);
        let layout_dirty = indices.iter().any(|i| {
            nodes[*i].component.as_ref().is_some_and(|c| {
                c.scope.dirty().contains(Phase::Layout)
                    || c.scope.dirty().contains(Phase::Composition)
            })
        });
        if layout_dirty {
            return None;
        }
        let id = nodes[index].id;
        let cached = (cache.layouts.get(&id)).filter(|c| c.constraints == constraints)?;
        if !cached.reads.iter().all(|&read| self.reads_the_same(read)) {
            return None;
        }
        for (id, layout) in &cached.nodes {
            if let Some(i) = index_of(nodes, *id) {
                self.layout[i] = layout.clone();
                self.filled[i] = true;
            }
        }
        self.reused += 1;
        Some(cached.result)
    }

    fn reads_the_same(&mut self, read: OutsideRead) -> bool {
        match read {
            OutsideRead::Size(id, size) => {
                index_of(self.nodes, id).is_some_and(|i| self.layout[i].size == size)
            }
            OutsideRead::NaturalWidth(id, width) => {
                let graph = self.graph;
                index_of(self.nodes, id).is_some_and(|i| {
                    graph.read_by_probe(i).all(|read| self.filled[read])
                        && self.natural_width_at(i) == width
                })
            }
        }
    }
}

impl View {
    pub(super) fn record_layouts(&mut self, components: Vec<(usize, Constraints)>) {
        for (index, constraints) in components {
            let mut indices = BTreeSet::new();
            collect_descendants(&self.nodes, index, &mut indices);
            let nodes = indices
                .iter()
                .map(|i| (self.nodes[*i].id, self.layout[*i].clone()))
                .collect();
            let reads = (self.graph.read_into(&indices))
                .filter_map(|(source, part)| self.outside_read(source, part))
                .collect();
            let _layout_of_the_previous_frame = self.retained.layouts.insert(
                self.nodes[index].id,
                Measured {
                    constraints,
                    reads,
                    result: self.layout[index].size,
                    nodes,
                },
            );
            self.stats.measured_components += 1;
        }
    }

    fn outside_read(&self, source: usize, part: Part) -> Option<OutsideRead> {
        let (id, layout) = (self.nodes[source].id, &self.layout[source]);
        match part {
            Part::NaturalWidth => {
                (layout.natural_width).map(|width| OutsideRead::NaturalWidth(id, width))
            }
            _ => Some(OutsideRead::Size(id, layout.size)),
        }
    }

    pub(super) fn release_hidden_components(&mut self) {
        for (node, layout) in self.nodes.iter().zip(&self.layout) {
            if layout.visibility == Visibility::Hidden
                && let Some(component) = &node.component
            {
                component.scope.forget(Phase::Layout);
                component.scope.forget(Phase::Paint);
                self.retained.remove_component(node.id);
            }
        }
    }

    pub(super) fn paint(
        &mut self,
        index: usize,
        position: Point,
        origin: Point,
        transform: Transform,
        inherited: Inherited,
        text: &mut impl TextMeasurer,
    ) {
        let Some(component) = self.nodes[index].component.clone() else {
            self.paint_inner(index, position, origin, transform, inherited, text);
            return;
        };
        let (outer, presented) =
            self.open_outer_layers(index, position, origin, transform, inherited);
        let presented = presented.placed_at(position);
        let placed = presented.transform;
        let id = self.nodes[index].id;
        let culling = presented.culling.in_frame(placed);
        let laid_out = inherited.laid_out.offset(position.x, position.y);
        let place = PaintingPlace {
            placed,
            resting: self.routing.moving.at_rest(placed),
            laid_out,
            viewport: self.viewport_origin,
        };
        let fast_matches = self.can_reuse_painting_fast(id, &presented, &inherited, culling);
        if fast_matches && let Some(reprojected) = self.reproject_painting(id, &place) {
            self.reuse_painting(id, position, inherited.clips, reprojected, outer);
            return;
        }
        let mut indices = Vec::new();
        collect_descendants_vec(&self.nodes, index, &mut indices);
        indices.sort_unstable();
        let mut descendant_ids: Vec<NodeId> = indices.iter().map(|&i| self.nodes[i].id).collect();
        descendant_ids.sort_unstable();
        let key = self.paint_key(index, &indices, &descendant_ids, &presented, &inherited);
        if !fast_matches {
            let editing = (key.interaction.focused)
                .is_some_and(|focused| self.editing.edits.contains_key(&focused.node));
            let subtree_dirty = indices.iter().any(|i| self.nodes[*i].component_is_dirty());
            let current = (self.retained.paintings.get(&id)).is_some_and(|painting| {
                painting.key == key
                    && (painting.culled_outside).is_none_or(|painted| painted.covers(culling))
            });
            if !editing
                && !subtree_dirty
                && current
                && let Some(reprojected) = self.reproject_painting(id, &place)
            {
                self.reuse_painting(id, position, inherited.clips, reprojected, outer);
                return;
            }
        }
        let canvas = self.painting.open_items();
        let isolated = self.isolate();
        let culled_around = std::mem::take(&mut self.painting.culled);
        let inside = Inherited {
            clips: &[],
            laid_out,
            ..inherited
        };
        component.scope.track(Phase::Paint, || {
            self.paint_presented(index, Point::default(), &presented, inside, text);
        });
        let collected = self.restore(isolated);
        let culled = std::mem::replace(&mut self.painting.culled, culled_around);
        let items = self.painting.close_items(canvas).into();
        let painting = self.build_painting(PaintedSubtree {
            id,
            indices: &indices,
            descendant_ids,
            key,
            items,
            place,
            collected,
            culled_outside: culled.then_some(culling),
        });
        let around_moving = self.routing.moving.current;
        let around_follower = self.routing.moving.current_follower;
        for &i in &indices {
            self.layout[i].painted_group = self.layout[i].painted_group.or(around_follower);
            if let Some(shown) = &mut self.layout[i].shown_bounds {
                shown.group = shown.group.or(around_moving);
            }
        }
        let mut moving = self.routing.moving.inside();
        moving.place(&painting.moving, Transform::IDENTITY);
        let unmoved = Reprojected::unmoved(moving, painting.shared.clone());
        let _painting_of_the_previous_frame = self.retained.paintings.insert(id, painting);
        self.stats.painted_components += 1;
        self.place_painting(id, position, inherited.clips, unmoved);
        self.close_outer_layers(outer);
    }

    fn reuse_painting(
        &mut self,
        id: NodeId,
        position: Point,
        clips: &[super::HitClip],
        reprojected: Reprojected,
        outer: paint::OuterLayers,
    ) {
        self.stats.reused_components += 1;
        self.restore_painting(id, &reprojected);
        self.place_painting(id, position, clips, reprojected);
        self.close_outer_layers(outer);
    }

    fn build_painting(&self, painted: PaintedSubtree<'_>) -> Painting {
        let PaintedSubtree {
            id,
            indices,
            descendant_ids,
            key,
            items,
            place,
            collected,
            culled_outside,
        } = painted;
        let fields = if self.editing.positions.is_empty() {
            Vec::new()
        } else {
            (indices.iter())
                .filter_map(|i| {
                    let id = self.nodes[*i].id;
                    self.editing
                        .positions
                        .get(&id)
                        .map(|field| (id, field.scale))
                })
                .collect()
        };
        let modal =
            !self.tree_index.modals().is_empty() && indices.iter().any(|&i| self.is_modal(i));
        let mut geometry = Vec::with_capacity(indices.len());
        geometry.extend(indices.iter().map(|&i| RetainedGeometry {
            index: i,
            node: self.nodes[i].id,
            rect: self.layout[i].rect,
            painted_group: self.layout[i].painted_group,
            shown_bounds: self.layout[i].shown_bounds,
        }));
        Painting {
            tree_revision: self.tree_index.revision(),
            layout_revision: self.stats.layouts,
            descendant_ids,
            component_descendants: indices
                .iter()
                .copied()
                .filter(|&i| self.nodes[i].component.is_some())
                .collect(),
            key,
            items,
            place,
            hits: collected.hits,
            moving: collected.moving.into_groups(),
            followers: (collected.followers.into_iter())
                .map(|follower| follower.in_component(id))
                .collect(),
            above: collected.above,
            flown: collected.flown,
            geometry,
            fields,
            accessibility_geometry: collected.geometry.into_iter().collect(),
            scroll_geometry: collected.scroll_geometry.into_iter().collect(),
            shared: collected.shared,
            holds_leaving_shared: collected.holds_leaving_shared,
            modal,
            culled_outside,
        }
    }
}

struct PaintedSubtree<'a> {
    id: NodeId,
    indices: &'a [usize],
    descendant_ids: Vec<NodeId>,
    key: PaintKey,
    items: Arc<[Painted]>,
    place: PaintingPlace,
    collected: Collected,
    culled_outside: Option<Culling>,
}

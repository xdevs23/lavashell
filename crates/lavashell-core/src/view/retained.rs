// SPDX-License-Identifier: GPL-3.0-only
mod placement;

use super::crossing::Crossed;
use super::moving::MovingGroup;
use super::output::{GroupId, Painted};
use super::paint::{
    Above, Culling, Detached, Inherited, PaintingMove, Presented, PresentedLook, Reprojected,
    SharedPresence,
};
use super::{PaintedHit, TextMeasurer, View, accessibility, paint, scroll_followers};
use crate::geometry::{Constraints, Point, Rect, Scale, Size};
use crate::reactive::Phase;
use crate::scene::Transform;
use crate::style::ContentColors;
use crate::ui::{NodeId, Part};
use crate::units::Dp;
use crate::view::component::{collect_descendants, index_of};
use crate::view::focus::{FocusSource, FocusedNode};
use crate::view::layout::{Layout, Measuring, Visibility};
use lavashell_enum_values::FlagSet;
use std::collections::{BTreeMap, BTreeSet};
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

struct Painting {
    key: PaintKey,
    items: Arc<[Painted]>,
    place: PaintingPlace,
    hits: Vec<PaintedHit>,
    moving: Vec<MovingGroup>,
    followers: Vec<scroll_followers::ScrollFollower>,
    above: Vec<Above>,
    flown: BTreeMap<NodeId, Detached>,
    geometry: Vec<(NodeId, Rect, Option<GroupId>)>,
    fields: Vec<(NodeId, Scale)>,
    accessibility_geometry: Vec<(NodeId, accessibility::SemanticGeometry)>,
    shared: Vec<SharedPresence>,
    holds_leaving_shared: bool,
    modal: bool,
    culled_outside: Option<Culling>,
}

#[derive(PartialEq)]
struct InteractionKey {
    focused: Option<FocusedNode>,
    focus_source: Option<FocusSource>,
    pointers: Vec<PointerKey>,
    window_focused: bool,
    modal_root: Option<NodeId>,
}

#[derive(Default, PartialEq)]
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
        self.paintings.retain(|key, painting| {
            !ids.contains(key) && !painting.geometry.iter().any(|(id, _, _)| ids.contains(id))
        });
    }

    pub fn clear(&mut self) {
        self.paintings.clear();
        self.layouts.clear();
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
        let mut indices = BTreeSet::new();
        collect_descendants(&self.nodes, index, &mut indices);
        let key = self.paint_key(index, &indices, &presented, &inherited);
        let editing = (key.interaction.focused)
            .is_some_and(|focused| self.editing.edits.contains_key(&focused.node));
        let subtree_dirty = indices.iter().any(|i| self.nodes[*i].component_is_dirty());
        let culling = presented.culling.in_frame(placed);
        let current = (self.retained.paintings.get(&id)).is_some_and(|painting| {
            painting.key == key
                && (painting.culled_outside).is_none_or(|painted| painted.covers(culling))
        });
        let laid_out = inherited.laid_out.offset(position.x, position.y);
        let place = PaintingPlace {
            placed,
            resting: self.routing.moving.at_rest(placed),
            laid_out,
            viewport: self.viewport_origin,
        };
        let reprojected = (!editing && !subtree_dirty && current)
            .then(|| self.reproject_painting(id, &place))
            .flatten();
        if let Some(reprojected) = reprojected {
            self.stats.reused_components += 1;
            self.restore_painting(id, &reprojected);
            self.place_painting(id, position, inherited.clips, reprojected);
            self.close_outer_layers(outer);
            return;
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
        let painting = Painting {
            key,
            items: self.painting.close_items(canvas).into(),
            place,
            hits: collected.hits,
            moving: collected.moving.into_groups(),
            followers: (collected.followers.into_iter())
                .map(|follower| follower.in_component(id))
                .collect(),
            above: collected.above,
            flown: collected.flown,
            geometry: (indices.iter())
                .map(|i| {
                    (
                        self.nodes[*i].id,
                        self.layout[*i].rect,
                        self.layout[*i].painted_group,
                    )
                })
                .collect(),
            fields: (indices.iter())
                .filter_map(|i| {
                    let id = self.nodes[*i].id;
                    self.editing
                        .positions
                        .get(&id)
                        .map(|field| (id, field.scale))
                })
                .collect(),
            accessibility_geometry: collected.geometry.into_iter().collect(),
            shared: collected.shared,
            holds_leaving_shared: collected.holds_leaving_shared,
            modal: indices.iter().any(|&i| self.is_modal(i)),
            culled_outside: culled.then_some(culling),
        };
        let around = self.routing.moving.current_follower;
        for &i in &indices {
            self.layout[i].painted_group = self.layout[i].painted_group.or(around);
        }
        let mut moving = self.routing.moving.inside();
        moving.place(&painting.moving, Transform::IDENTITY);
        let unmoved = Reprojected::unmoved(moving, painting.shared.clone());
        let _painting_of_the_previous_frame = self.retained.paintings.insert(id, painting);
        self.stats.painted_components += 1;
        self.place_painting(id, position, inherited.clips, unmoved);
        self.close_outer_layers(outer);
    }

    fn paint_key(
        &self,
        root: usize,
        indices: &BTreeSet<usize>,
        presented: &Presented,
        inherited: &Inherited,
    ) -> PaintKey {
        let ids = indices
            .iter()
            .map(|i| self.nodes[*i].id)
            .collect::<BTreeSet<_>>();
        let local = |id: Option<NodeId>| id.filter(|id| ids.contains(id));
        let focused =
            (self.routing.focus.focused_node()).filter(|focused| ids.contains(&focused.node));
        PaintKey {
            look: presented.look(),
            sizes: indices
                .iter()
                .map(|i| (self.nodes[*i].id, self.layout[*i].size))
                .collect(),
            hidden: (indices.iter())
                .filter(|i| self.layout[**i].visibility == Visibility::Hidden)
                .map(|i| self.nodes[*i].id)
                .collect(),
            selectable: (indices.iter())
                .filter(|i| self.text_selectable(**i))
                .map(|i| self.nodes[*i].id)
                .collect(),
            starts: (indices.iter())
                .flat_map(|i| {
                    let id = self.nodes[*i].id;
                    (self.layout[*i].starts.iter()).map(move |start| (id, *start))
                })
                .collect(),
            interaction: InteractionKey {
                focused,
                focus_source: focused.and(self.routing.focus.source()),
                pointers: (self.routing.pointers.values())
                    .map(|pointer| PointerKey {
                        capture: local(pointer.capture()),
                        over: local(pointer.over()),
                        hover_target: local(pointer.hover_target()),
                    })
                    .filter(|pointer| *pointer != PointerKey::default())
                    .collect(),
                window_focused: self.window_focused,
                modal_root: self.routing.modal_root,
            },
            leaving: self
                .painting
                .sibling_orders
                .leaving_under(ids.iter().copied(), |id| self.transitions.is_leaving(id)),
            crossed: (indices.iter())
                .filter(|i| **i != root)
                .filter_map(|i| Some((self.nodes[*i].id, self.crossings.crossed(*i)?.clone())))
                .collect(),
            content_colors: inherited.content_colors.clone(),
            source: inherited.source,
            shown_grafts: (indices.iter())
                .filter_map(|i| {
                    let node = &self.nodes[*i];
                    let namespace = paint::graft::grafted_namespace(node)?;
                    Some((
                        node.id,
                        self.painting.graft_showing.shows(namespace, node.id),
                    ))
                })
                .collect(),
        }
    }
}

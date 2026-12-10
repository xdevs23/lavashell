// SPDX-License-Identifier: GPL-3.0-only
use super::{InteractionKey, PaintKey, PaintingPlace, PointerKey};
use crate::geometry::{Point, Scale};
use crate::ui::NodeId;
use crate::view::layout::{ShownBounds, Visibility};
use crate::view::output::{GroupId, Painted, placed_at};
use crate::view::paint::{self, Culling, Inherited, Presented, Reprojected};
use crate::view::{Hit, HitArea, HitClip, PaintedHit, TextTarget, View};

impl View {
    pub(super) fn paint_key(
        &self,
        root: usize,
        indices: &[usize],
        sorted_ids: &[NodeId],
        presented: &Presented,
        inherited: &Inherited,
    ) -> PaintKey {
        let contains_id = |id: NodeId| sorted_ids.binary_search(&id).is_ok();
        let local = |id: Option<NodeId>| id.filter(|&id| contains_id(id));
        let focused =
            (self.routing.focus.focused_node()).filter(|focused| contains_id(focused.node));
        let mut sizes = Vec::with_capacity(indices.len());
        let mut hidden = Vec::new();
        let mut selectable = Vec::new();
        let start_count: usize = indices.iter().map(|&i| self.layout[i].starts.len()).sum();
        let mut starts = Vec::with_capacity(start_count);
        for &i in indices {
            let id = self.nodes[i].id;
            let layout = &self.layout[i];
            sizes.push((id, layout.size));
            if layout.visibility == Visibility::Hidden {
                hidden.push(id);
            }
            if self.text_selectable(i) {
                selectable.push(id);
            }
            starts.extend(layout.starts.iter().map(|&start| (id, start)));
        }
        let pointers = if self.routing.pointers.is_empty() {
            Vec::new()
        } else {
            (self.routing.pointers.values())
                .map(|pointer| PointerKey {
                    capture: local(pointer.capture()),
                    over: local(pointer.over()),
                    hover_target: local(pointer.hover_target()),
                })
                .filter(|pointer| *pointer != PointerKey::default())
                .collect()
        };
        let leaving = if self.transitions.has_departures() {
            self.painting
                .sibling_orders
                .leaving_under(sorted_ids.iter().copied(), |id| {
                    self.transitions.is_leaving(id)
                })
        } else {
            Vec::new()
        };
        let crossed = if self.crossings.is_empty() {
            Vec::new()
        } else {
            (indices.iter())
                .filter(|i| **i != root)
                .filter_map(|i| Some((self.nodes[*i].id, self.crossings.crossed(*i)?.clone())))
                .collect()
        };
        let shown_grafts = if self.tree_index.grafts().is_empty() {
            Vec::new()
        } else {
            (indices.iter())
                .filter_map(|i| {
                    let node = &self.nodes[*i];
                    let namespace = paint::graft::grafted_namespace(node)?;
                    Some((
                        node.id,
                        self.painting.graft_showing.shows(namespace, node.id),
                    ))
                })
                .collect()
        };
        PaintKey {
            look: presented.look(),
            sizes,
            hidden,
            selectable,
            starts,
            interaction: InteractionKey {
                focused,
                focus_source: focused.and(self.routing.focus.source()),
                pointers,
                window_focused: self.window_focused,
                modal_root: self.routing.modal_root,
            },
            leaving,
            crossed,
            content_colors: inherited.content_colors.clone(),
            source: inherited.source,
            shown_grafts,
        }
    }

    pub(super) fn can_reuse_painting_fast(
        &self,
        id: NodeId,
        presented: &Presented,
        inherited: &Inherited,
        culling: Culling,
    ) -> bool {
        let Some(revision) = self.tree_index.revision() else {
            return false;
        };
        let Some(painting) = self.retained.paintings.get(&id) else {
            return false;
        };
        if painting.tree_revision != Some(revision)
            || painting.layout_revision != self.stats.layouts
            || painting.key.source != inherited.source
            || painting.key.content_colors != *inherited.content_colors
            || painting.key.look != presented.look()
            || painting
                .culled_outside
                .is_some_and(|painted| !painted.covers(culling))
        {
            return false;
        }
        if !self.crossings.is_empty()
            || self.transitions.has_departures()
            || !self.tree_index.grafts().is_empty()
            || !painting.key.crossed.is_empty()
            || !painting.key.leaving.is_empty()
            || !painting.key.shown_grafts.is_empty()
        {
            return false;
        }
        if painting.key.interaction.window_focused != self.window_focused
            || painting.key.interaction.modal_root != self.routing.modal_root
        {
            return false;
        }
        let focused = (self.routing.focus.focused_node())
            .filter(|focused| painting.contains_descendant(focused.node));
        if focused != painting.key.interaction.focused
            || focused.and(self.routing.focus.source()) != painting.key.interaction.focus_source
            || focused.is_some_and(|focused| self.editing.edits.contains_key(&focused.node))
        {
            return false;
        }
        if self.routing.pointers.is_empty() {
            if !painting.key.interaction.pointers.is_empty() {
                return false;
            }
        } else {
            let local = |node: Option<NodeId>| node.filter(|&id| painting.contains_descendant(id));
            let pointers = (self.routing.pointers.values())
                .map(|pointer| PointerKey {
                    capture: local(pointer.capture()),
                    over: local(pointer.over()),
                    hover_target: local(pointer.hover_target()),
                })
                .filter(|pointer| *pointer != PointerKey::default());
            if !pointers.eq(painting.key.interaction.pointers.iter().copied()) {
                return false;
            }
        }
        !painting
            .component_descendants
            .iter()
            .any(|&i| self.nodes[i].component_is_dirty())
    }

    pub(super) fn reproject_painting(
        &mut self,
        id: NodeId,
        place: &PaintingPlace,
    ) -> Option<Reprojected> {
        if let Some(painting) = self.retained.paintings.get(&id)
            && painting.shared.is_empty()
        {
            if painting.holds_leaving_shared && painting.place != *place {
                return None;
            }
            let painting_move = painting.place.moved_to(place);
            let mut moving = self.routing.moving.inside();
            moving.place(&painting.moving, painting_move.moved);
            return Some(Reprojected::simple(
                moving,
                painting_move.moved,
                painting_move.moved_at_rest,
            ));
        }
        let painting = self.retained.paintings.remove(&id)?;
        let painting_move = painting.place.moved_to(place);
        let leaving_shared_unmoved = !painting.holds_leaving_shared || painting.place == *place;
        let reprojected = leaving_shared_unmoved
            .then(|| self.reproject_shared(&painting.shared, &painting.moving, &painting_move))
            .flatten();
        let _no_painting_while_it_was_taken = self.retained.paintings.insert(id, painting);
        reprojected
    }

    pub(super) fn restore_painting(&mut self, id: NodeId, placement: &Reprojected) {
        let Some(painting) = self.retained.paintings.get(&id) else {
            return;
        };
        let around_moving = self.routing.moving.current;
        let around_follower = self.routing.moving.current_follower;
        let moved = placement.moved;
        if placement.has_frames() {
            let geometry: Vec<_> = (painting.geometry.iter())
                .filter_map(|&entry| {
                    let index = self
                        .nodes
                        .get(entry.index)
                        .is_some_and(|n| n.id == entry.node)
                        .then_some(entry.index)
                        .or_else(|| self.tree_index.index_of(entry.node))?;
                    let shown = entry.shown_bounds.map(|bounds| ShownBounds {
                        rect: moved.rect(bounds.rect),
                        group: bounds.group.or(around_moving),
                    });
                    Some((
                        index,
                        placement.inside(self, entry.node).rect(entry.rect),
                        entry.painted_group.or(around_follower),
                        shown,
                    ))
                })
                .collect();
            for (index, rect, group, shown) in geometry {
                self.layout[index].rect = rect;
                self.layout[index].painted_group = group;
                self.layout[index].shown_bounds = shown;
            }
        } else {
            for &entry in &painting.geometry {
                let index = self
                    .nodes
                    .get(entry.index)
                    .is_some_and(|n| n.id == entry.node)
                    .then_some(entry.index)
                    .or_else(|| self.tree_index.index_of(entry.node));
                if let Some(index) = index {
                    self.layout[index].rect = moved.rect(entry.rect);
                    self.layout[index].painted_group = entry.painted_group.or(around_follower);
                    self.layout[index].shown_bounds =
                        entry.shown_bounds.map(|bounds| ShownBounds {
                            rect: moved.rect(bounds.rect),
                            group: bounds.group.or(around_moving),
                        });
                }
            }
        }
        let moved = placement.moved.scale;
        for (node, scale) in &painting.fields {
            if let Some(field) = self.editing.positions.get_mut(node) {
                field.scale = Scale {
                    x: scale.x * moved.x,
                    y: scale.y * moved.y,
                };
            }
        }
        self.restore_input_hits(id);
    }

    fn restore_input_hits(&mut self, id: NodeId) {
        let Some(painting) = self.retained.paintings.get_mut(&id) else {
            return;
        };
        let input_hits = (painting.hits.iter_mut()).filter_map(|hit| match hit {
            PaintedHit::Input(hit) => Some(hit),
            PaintedHit::Tooltip { .. }
            | PaintedHit::HoverTarget { .. }
            | PaintedHit::HoverFollower { .. }
            | PaintedHit::CursorArea { .. }
            | PaintedHit::WindowRegion { .. }
            | PaintedHit::Graft(_) => None,
        });
        for hit in input_hits {
            let index = self.tree_index.index_of(hit.id);
            if let Some(target) = hit.input {
                hit.input = index.map(|index| TextTarget { index, ..target });
            } else if let Some(index) = index {
                hit.use_gestures_of(&self.nodes[index]);
            }
        }
    }

    pub(super) fn place_painting(
        &mut self,
        id: NodeId,
        position: Point,
        clips: &[HitClip],
        placement: Reprojected,
    ) {
        let Some(painting) = self.retained.paintings.get(&id) else {
            return;
        };
        let moved = placement.moved;
        let above: Vec<_> = (painting.above.iter())
            .map(|above| above.moved_by(placement.around(self, above.node())))
            .collect();
        let flown: Vec<_> = (painting.flown.iter())
            .map(|(node, flown)| (*node, flown.moved_by(placement.around(self, *node))))
            .collect();
        let around = self.routing.moving.current;
        if painting.modal {
            self.routing.shut_off_hits_below_modal();
        }
        self.painting.culled |= painting.culled_outside.is_some();
        self.routing.moving.adopt(placement.moving);
        let accessibility = if self.accessibility.active {
            let text_geometry = self.accessibility.text_geometry;
            (painting.accessibility_geometry.iter())
                .map(|(node, geometry)| {
                    let defer_clips = self
                        .routing
                        .moving
                        .defers_clips(geometry.group.or(around), text_geometry);
                    (*node, geometry.placed(moved, clips, around, defer_clips))
                })
                .collect()
        } else {
            Vec::new()
        };
        for &(node, geometry) in &painting.scroll_geometry {
            let _geometry_of_the_previous_frame = self
                .painting
                .scroll_geometry
                .insert(node, geometry.placed(moved, around));
        }
        self.followers.extend(painting.followers.iter().cloned());
        self.painting.above.extend(above);
        self.painting.flown.extend(flown);
        (self.painting.shared)
            .extend((placement.shared.into_iter()).map(|shared| shared.inside(around)));
        self.painting.holds_leaving_shared |= painting.holds_leaving_shared;
        self.painting.presented.extend(placement.presented);
        for hit in &painting.hits {
            let area = hit.area();
            let inner = (area.clips.iter()).map(|clip| {
                let clip = clip.mapped(moved);
                clip.in_group(clip.group.or(around))
            });
            let area = HitArea {
                rect: moved.rect(area.rect),
                clips: clips.iter().copied().chain(inner).collect(),
                group: area.group.or(around),
            };
            self.routing.painted_hits.push(match hit {
                PaintedHit::Input(hit) => PaintedHit::Input(Hit {
                    area,
                    input: hit.input.map(|target| target.mapped(moved)),
                    ..hit.clone()
                }),
                PaintedHit::Tooltip { id, .. } => PaintedHit::Tooltip { id: *id, area },
                PaintedHit::HoverTarget { id, .. } => PaintedHit::HoverTarget { id: *id, area },
                PaintedHit::HoverFollower { id, laid_out, .. } => PaintedHit::HoverFollower {
                    id: *id,
                    area,
                    laid_out: *laid_out,
                },
                PaintedHit::CursorArea { id, cursor, .. } => PaintedHit::CursorArea {
                    id: *id,
                    area,
                    cursor: *cursor,
                },
                PaintedHit::WindowRegion {
                    id,
                    content,
                    region,
                    ..
                } => PaintedHit::WindowRegion {
                    id: *id,
                    area,
                    content: moved.rect(*content),
                    region: *region,
                },
                PaintedHit::Graft(graft) => PaintedHit::Graft(graft.placed_in(area)),
            });
        }
        for (node, geometry) in accessibility {
            let _geometry_of_the_previous_frame =
                self.accessibility.geometry.insert(node, geometry);
        }
        let items = painting.items.clone();
        self.painting.canvas.nest(Painted::Group {
            id: GroupId::Component(id),
            group: placed_at(position),
            items,
        });
    }
}

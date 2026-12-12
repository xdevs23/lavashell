// SPDX-License-Identifier: GPL-3.0-only
use super::PaintingPlace;
use crate::geometry::{Point, Scale};
use crate::scene::Transform;
use crate::ui::NodeId;
use crate::view::layout::ShownBounds;
use crate::view::output::{GroupId, Painted, placed_at};
use crate::view::paint::Reprojected;
use crate::view::{Hit, HitArea, HitClip, PaintedHit, TextTarget, View};

impl View {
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
        let needs_hit_refresh = painting.tree_revision != self.tree_index.revision()
            || painting.composition_revision != self.composition_revision();
        let moved = placement.moved.scale;
        for (node, scale) in &painting.fields {
            if let Some(field) = self.editing.positions.get_mut(node) {
                field.scale = Scale {
                    x: scale.x * moved.x,
                    y: scale.y * moved.y,
                };
            }
        }
        if needs_hit_refresh {
            self.restore_input_hits(id);
        }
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
        let identity_place = moved == Transform::IDENTITY && clips.is_empty() && around.is_none();
        for hit in &painting.hits {
            let placed = if identity_place {
                hit.clone()
            } else {
                place_painted_hit(hit, moved, clips, around)
            };
            self.routing.painted_hits.push(placed);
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

fn place_painted_hit(
    hit: &PaintedHit,
    moved: Transform,
    clips: &[HitClip],
    around: Option<GroupId>,
) -> PaintedHit {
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
    match hit {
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
    }
}

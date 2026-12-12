// SPDX-License-Identifier: GPL-3.0-only
use super::{
    ChildSlot, HitSegment, Painting, PaintingPlace, PlacementInput, RetainedHits, SlotCulling,
};
use crate::geometry::Scale;
use crate::scene::Transform;
use crate::ui::NodeId;
use crate::view::accessibility::AccessibilityExport;
use crate::view::input::InputRouting;
use crate::view::layout::ShownBounds;
use crate::view::output::{GroupId, Painted, PlacedComponent, placed_at};
use crate::view::paint::{Above, Detached, Inherited, PaintOutput, Reprojected, Source};
use crate::view::parents::ROOT;
use crate::view::scroll_followers::ScrollFollowers;
use crate::view::{Hit, HitArea, HitClip, PaintedHit, TextMeasurer, TextTarget, View};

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
            return Some(Reprojected::simple(moving, &painting_move));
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
        let refresh = |hits: &mut [PaintedHit]| {
            for hit in hits {
                let PaintedHit::Input(hit) = hit else {
                    continue;
                };
                let index = self.tree_index.index_of(hit.id);
                if let Some(target) = hit.input {
                    hit.input = index.map(|index| TextTarget { index, ..target });
                } else if let Some(index) = index {
                    hit.use_gestures_of(&self.nodes[index]);
                }
            }
        };
        match &mut painting.hits {
            RetainedHits::Flat(hits) => refresh(hits),
            RetainedHits::Segmented(segments) => {
                for segment in segments {
                    if let HitSegment::Hits(hits) = segment {
                        refresh(hits);
                    }
                }
            }
        }
    }

    pub(super) fn place_painting(
        &mut self,
        target: PlacementInput<'_>,
        mut placement: Reprojected,
        text: &mut impl TextMeasurer,
    ) {
        let needs_take = self.retained.paintings.get(&target.id).is_some_and(|p| {
            !p.child_slots.is_empty() || matches!(p.hits, RetainedHits::Segmented(_))
        });
        if needs_take {
            let Some(painting) = self.retained.paintings.remove(&target.id) else {
                return;
            };
            self.place_taken_painting(&painting, &target, placement, text);
            let _no_painting_while_it_was_taken =
                self.retained.paintings.insert(target.id, painting);
            return;
        }
        let Some(painting) = self.retained.paintings.get(&target.id) else {
            return;
        };
        let around = self.routing.moving.current;
        let above: Vec<_> = (painting.above.iter())
            .map(|above| above.moved_by(placement.around(self, above.node())))
            .collect();
        let flown: Vec<_> = (painting.flown.iter())
            .map(|(node, flown)| (*node, flown.moved_by(placement.around(self, *node))))
            .collect();
        let moved = placement.moved;
        apply_painting_fields(
            painting,
            target.clips,
            &mut placement,
            around,
            MovedDetached { above, flown },
            &mut PlacementTargets {
                painting: &mut self.painting,
                routing: &mut self.routing,
                followers: &mut self.followers,
                accessibility: &mut self.accessibility,
            },
        );
        if let RetainedHits::Flat(hits) = &painting.hits {
            push_placed_hits(
                &mut self.routing.painted_hits,
                hits,
                moved,
                target.clips,
                around,
            );
        }
        let items = painting.items.clone();
        self.emit_component_items(target.id, target.position, items, target.target_slot);
    }

    fn place_taken_painting(
        &mut self,
        painting: &Painting,
        target: &PlacementInput<'_>,
        mut placement: Reprojected,
        text: &mut impl TextMeasurer,
    ) {
        let around = self.routing.moving.current;
        let around_follower = self.routing.moving.current_follower;
        let above: Vec<_> = (painting.above.iter())
            .map(|above| above.moved_by(placement.around(self, above.node())))
            .collect();
        let flown: Vec<_> = (painting.flown.iter())
            .map(|(node, flown)| (*node, flown.moved_by(placement.around(self, *node))))
            .collect();
        apply_painting_fields(
            painting,
            target.clips,
            &mut placement,
            around,
            MovedDetached { above, flown },
            &mut PlacementTargets {
                painting: &mut self.painting,
                routing: &mut self.routing,
                followers: &mut self.followers,
                accessibility: &mut self.accessibility,
            },
        );
        let moved = placement.moved;
        let child_context = ChildPlacementContext {
            target,
            placement: &placement,
            around,
            around_follower,
        };
        match &painting.hits {
            RetainedHits::Flat(hits) => {
                push_placed_hits(
                    &mut self.routing.painted_hits,
                    hits,
                    moved,
                    target.clips,
                    around,
                );
            }
            RetainedHits::Segmented(segments) => {
                for segment in segments {
                    match segment {
                        HitSegment::Hits(hits) => {
                            push_placed_hits(
                                &mut self.routing.painted_hits,
                                hits,
                                moved,
                                target.clips,
                                around,
                            );
                        }
                        HitSegment::ModalCutoff => self.shut_off_hits_below_modal(),
                        HitSegment::Child(slot_index) => {
                            if let Some(slot) = painting.child_slots.get(*slot_index) {
                                self.paint_child_slot(slot, &child_context, text);
                            }
                        }
                    }
                }
            }
        }
        self.emit_component_items(
            target.id,
            target.position,
            painting.items.clone(),
            target.target_slot,
        );
    }

    fn paint_child_slot(
        &mut self,
        slot: &ChildSlot,
        context: &ChildPlacementContext<'_>,
        text: &mut impl TextMeasurer,
    ) {
        let Some(child_index) = self
            .nodes
            .get(slot.index)
            .is_some_and(|node| node.id == slot.id)
            .then_some(slot.index)
            .or_else(|| self.tree_index.index_of(slot.id))
        else {
            return;
        };
        let composed_parent = self
            .nodes
            .get(slot.composed_parent_index)
            .is_some_and(|node| node.id == slot.composed_parent)
            .then_some(slot.composed_parent_index)
            .or_else(|| self.tree_index.index_of(slot.composed_parent))
            .unwrap_or(ROOT);
        let child_moved = if context.placement.has_frames() {
            context.placement.inside(self, slot.id)
        } else {
            context.placement.moved
        };
        let child_transform = child_moved.then(slot.transform);
        let child_culling = match slot.culling {
            SlotCulling::Inherited => context.target.culling,
            SlotCulling::Off => crate::view::paint::Culling::Off,
            SlotCulling::Scoped(culling) => culling.shown_from(child_moved),
        };
        let child_laid_out = slot
            .laid_out
            .offset(context.placement.shift.x, context.placement.shift.y);
        let saved_moving = self.routing.moving.current;
        let saved_follower = self.routing.moving.current_follower;
        self.routing.moving.current = slot.moving_group.or(context.around);
        self.routing.moving.current_follower = slot.follower_group.or(context.around_follower);
        let outside_culled = std::mem::take(&mut self.painting.culled);
        let previous_slot = self.painting.capturing_slot.replace(slot.id);
        let identity_clips = context.target.clips.is_empty()
            && child_moved == Transform::IDENTITY
            && context.around.is_none();
        if identity_clips {
            let inherited = Inherited {
                clips: &slot.clips,
                content_colors: &slot.content_colors,
                source: Source::Composition,
                composed_parent,
                laid_out: child_laid_out,
                culling: child_culling,
            };
            self.paint(
                child_index,
                slot.position,
                slot.origin,
                child_transform,
                inherited,
                text,
            );
        } else {
            let child_clips: Vec<HitClip> = context
                .target
                .clips
                .iter()
                .copied()
                .chain(slot.clips.iter().map(|clip| {
                    let clip = clip.mapped(child_moved);
                    clip.in_group(clip.group.or(context.around))
                }))
                .collect();
            let inherited = Inherited {
                clips: &child_clips,
                content_colors: &slot.content_colors,
                source: Source::Composition,
                composed_parent,
                laid_out: child_laid_out,
                culling: child_culling,
            };
            self.paint(
                child_index,
                slot.position,
                slot.origin,
                child_transform,
                inherited,
                text,
            );
        }
        self.painting.capturing_slot = previous_slot;
        let child_culled = std::mem::replace(&mut self.painting.culled, outside_culled);
        self.painting.culled |= child_culled;
        if child_culled {
            for &(group, covers) in &slot.scroll_covers {
                self.followers.record_culling(group, covers);
            }
        }
        self.routing.moving.current = saved_moving;
        self.routing.moving.current_follower = saved_follower;
    }

    fn emit_component_items(
        &mut self,
        id: NodeId,
        position: crate::geometry::Point,
        items: std::sync::Arc<[Painted]>,
        target_slot: bool,
    ) {
        let group = placed_at(position);
        if target_slot {
            self.painting
                .component_slots
                .insert(id, PlacedComponent { group, items });
        } else {
            self.painting.canvas.nest(Painted::Group {
                id: GroupId::Component(id),
                group,
                items,
            });
        }
    }
}

struct MovedDetached {
    above: Vec<Above>,
    flown: Vec<(NodeId, Detached)>,
}

struct PlacementTargets<'a> {
    painting: &'a mut PaintOutput,
    routing: &'a mut InputRouting,
    followers: &'a mut ScrollFollowers,
    accessibility: &'a mut AccessibilityExport,
}

fn apply_painting_fields(
    painting: &Painting,
    clips: &[HitClip],
    placement: &mut Reprojected,
    around: Option<GroupId>,
    detached: MovedDetached,
    targets: &mut PlacementTargets<'_>,
) {
    let moved = placement.moved;
    targets.painting.culled |= painting.culled_outside.is_some();
    targets
        .routing
        .moving
        .adopt(std::mem::take(&mut placement.moving));
    let accessibility = if targets.accessibility.active {
        let text_geometry = targets.accessibility.text_geometry;
        (painting.accessibility_geometry.iter())
            .map(|(node, geometry)| {
                let defer_clips = targets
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
        let _geometry_of_the_previous_frame = targets
            .painting
            .scroll_geometry
            .insert(node, geometry.placed(moved, around));
    }
    targets.followers.extend(painting.followers.iter().cloned());
    targets.painting.above.extend(detached.above);
    targets.painting.flown.extend(detached.flown);
    (targets.painting.shared).extend(
        (std::mem::take(&mut placement.shared).into_iter()).map(|shared| shared.inside(around)),
    );
    targets.painting.holds_leaving_shared |= painting.holds_leaving_shared;
    targets
        .painting
        .presented
        .extend(std::mem::take(&mut placement.presented));
    for (node, geometry) in accessibility {
        let _geometry_of_the_previous_frame = targets.accessibility.geometry.insert(node, geometry);
    }
}

struct ChildPlacementContext<'a> {
    target: &'a PlacementInput<'a>,
    placement: &'a Reprojected,
    around: Option<GroupId>,
    around_follower: Option<GroupId>,
}

fn push_placed_hits(
    out: &mut Vec<PaintedHit>,
    hits: &[PaintedHit],
    moved: Transform,
    clips: &[HitClip],
    around: Option<GroupId>,
) {
    let identity_place = moved == Transform::IDENTITY && clips.is_empty() && around.is_none();
    for hit in hits {
        let placed = if identity_place {
            hit.clone()
        } else {
            place_painted_hit(hit, moved, clips, around)
        };
        out.push(placed);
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

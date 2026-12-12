// SPDX-License-Identifier: GPL-3.0-only
use super::canvas::PaintedCanvas;
use crate::geometry::Point;
use crate::scene::Transform;
use crate::style::ContentColors;
use crate::ui::{Identity, Node, NodeId};
use crate::view::output::{GroupId, Painted};
use crate::view::paint::{self, Culling, Inherited};
use crate::view::sweep::Sweep;
use crate::view::{Hit, HitArea, HitClip, PaintedHit, View};

#[derive(Default)]
pub(in crate::view) struct ComponentCapture {
    pub(super) child_slots: Vec<ChildSlot>,
    pub(super) hit_segments: Vec<HitSegment>,
    pub(super) canvases: Vec<PaintedCanvas>,
}

#[derive(Clone, Copy)]
pub(super) enum SlotCulling {
    Inherited,
    Off,
    Scoped(Culling),
}

pub(super) struct ChildSlot {
    pub id: NodeId,
    pub index: usize,
    pub position: Point,
    pub origin: Point,
    pub transform: Transform,
    pub clips: Vec<HitClip>,
    pub content_colors: ContentColors,
    pub composed_parent_index: usize,
    pub composed_parent: NodeId,
    pub laid_out: Point,
    pub culling: SlotCulling,
    pub moving_group: Option<GroupId>,
    pub follower_group: Option<GroupId>,
    pub scroll_covers: Vec<(GroupId, Sweep)>,
    pub above_index: usize,
}

pub(super) enum HitSegment {
    Hits(Vec<PaintedHit>),
    ModalCutoff,
    Child(usize),
}

pub(super) enum RetainedHits {
    Flat(Vec<PaintedHit>),
    Segmented(Vec<HitSegment>),
}

impl View {
    pub(in crate::view) fn record_painted_canvas(
        &mut self,
        id: NodeId,
        index: usize,
        has_leaf: bool,
    ) {
        if let Some(capture) = self.painting.captures.last_mut() {
            capture.canvases.push(PaintedCanvas {
                id,
                index,
                has_leaf,
            });
        }
    }

    pub(in crate::view) fn shut_off_hits_below_modal(&mut self) {
        self.routing.shut_off_hits_below_modal();
        if let Some(capture) = self.painting.captures.last_mut() {
            let hits = std::mem::take(&mut self.routing.painted_hits);
            if !hits.is_empty() {
                capture.hit_segments.push(HitSegment::Hits(hits));
            }
            capture.hit_segments.push(HitSegment::ModalCutoff);
        }
    }

    pub(super) fn node_is_capturable_slot(&self, index: usize, id: NodeId) -> bool {
        let node = &self.nodes[index];
        node.component.is_some()
            && self.crossings.is_empty()
            && !self.transitions.paints_above(id)
            && node.transition.is_none()
            && matches!(node.identity, Identity::InParent)
    }

    pub(super) fn can_capture_child_slot(
        &self,
        index: usize,
        id: NodeId,
        source: paint::Source,
    ) -> bool {
        !self.painting.captures.is_empty()
            && self.painting.inline_depth == 0
            && source == paint::Source::Composition
            && self.node_is_capturable_slot(index, id)
    }

    pub(super) fn capture_child_slot(
        &mut self,
        index: usize,
        id: NodeId,
        position: Point,
        origin: Point,
        transform: Transform,
        inherited: Inherited,
    ) {
        let Some(capture) = self.painting.captures.last_mut() else {
            return;
        };
        let hits = std::mem::take(&mut self.routing.painted_hits);
        if !hits.is_empty() {
            capture.hit_segments.push(HitSegment::Hits(hits));
        }
        let slot_index = capture.child_slots.len();
        capture.hit_segments.push(HitSegment::Child(slot_index));
        let culling = if !self.painting.scroll_cullings.is_empty() {
            SlotCulling::Scoped(inherited.culling)
        } else if inherited.culling == Culling::Off {
            SlotCulling::Off
        } else {
            SlotCulling::Inherited
        };
        let scroll_covers = self
            .painting
            .scroll_cullings
            .iter()
            .filter_map(|&(group, covers)| Some((group, covers?)))
            .collect();
        let above_index = self.painting.above.len();
        capture.child_slots.push(ChildSlot {
            id,
            index,
            position,
            origin,
            transform,
            clips: inherited.clips.to_vec(),
            content_colors: inherited.content_colors.clone(),
            composed_parent_index: inherited.composed_parent,
            composed_parent: self.nodes[inherited.composed_parent].id,
            laid_out: inherited.laid_out,
            culling,
            moving_group: self.routing.moving.current,
            follower_group: self.routing.moving.current_follower,
            scroll_covers,
            above_index,
        });
        self.painting.canvas.nest(Painted::ComponentSlot(id));
    }
}

pub(super) fn collect_own_nodes(
    nodes: &[Node],
    index: usize,
    child_slots: &[ChildSlot],
    own_indices: &mut Vec<usize>,
    inline_components: &mut Vec<(usize, NodeId)>,
) {
    let id = nodes[index].id;
    own_indices.push(index);
    if nodes[index].component.is_some() {
        inline_components.push((index, id));
    }
    for &child in &nodes[index].children {
        let child_id = nodes[child].id;
        if child_slots.iter().any(|slot| slot.id == child_id) {
            continue;
        }
        collect_own_nodes(nodes, child, child_slots, own_indices, inline_components);
    }
}

pub(super) fn push_placed_hits(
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

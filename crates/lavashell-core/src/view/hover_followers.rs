// SPDX-License-Identifier: GPL-3.0-only
use super::component::index_of;
use super::{PassiveHit, View};
use crate::geometry::{Point, Rect, Size};
use crate::ui::{HoverAction, HoverInput, HoverPhase, NodeId};
use std::collections::BTreeMap;

pub(super) struct HoverFollowerHit {
    pub passive: PassiveHit,
    pub laid_out: Size,
}

#[derive(Default)]
pub(super) struct FollowedHovers {
    inside: BTreeMap<NodeId, FollowedHover>,
}

impl FollowedHovers {
    pub fn spot_of(&self, id: NodeId) -> Option<HoverSpot> {
        self.inside.get(&id).map(|followed| followed.spot)
    }
}

struct FollowedHover {
    spot: HoverSpot,
    action: Option<HoverAction>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct HoverSpot {
    position: Point,
    size: Size,
}

impl HoverSpot {
    fn within(painted: Point, rect: Rect, laid_out: Size) -> Self {
        let shown = Self {
            position: Point::new(painted.x - rect.x, painted.y - rect.y),
            size: rect.size(),
        };
        Self {
            position: shown.scaled_to(laid_out),
            size: laid_out,
        }
    }

    pub fn scaled_to(self, size: Size) -> Point {
        Point::new(
            self.position.x * (size.width / self.size.width),
            self.position.y * (size.height / self.size.height),
        )
    }

    fn input(self, phase: HoverPhase) -> HoverInput {
        HoverInput {
            position: self.position,
            size: self.size,
            phase,
        }
    }
}

impl FollowedHover {
    fn delivery(&self, phase: HoverPhase) -> Option<(HoverAction, HoverInput)> {
        (self.action.clone()).map(|action| (action, self.spot.input(phase)))
    }

    fn phase_after(&self, earlier: Option<&Self>) -> Option<HoverPhase> {
        match earlier {
            None => Some(HoverPhase::Entered),
            Some(earlier) if earlier.spot != self.spot => Some(HoverPhase::Moved),
            Some(_) => None,
        }
    }
}

impl View {
    pub(super) fn follow_hover(&mut self) {
        let followed = (self.hovered_spots().into_iter())
            .map(|(id, spot)| {
                let action =
                    index_of(&self.nodes, id).and_then(|i| self.nodes[i].hover_action.clone());
                (id, FollowedHover { spot, action })
            })
            .collect();
        let previous = std::mem::replace(&mut self.routing.followed_hovers.inside, followed);
        let current = &self.routing.followed_hovers.inside;
        let left = (previous.iter())
            .filter(|(id, _)| !current.contains_key(id))
            .filter_map(|(_, followed)| followed.delivery(HoverPhase::Left));
        let changed = current.iter().filter_map(|(id, followed)| {
            followed.delivery(followed.phase_after(previous.get(id))?)
        });
        let deliveries: Vec<_> = left.chain(changed).collect();
        self.show_hovered_effects();
        for (action, input) in deliveries {
            action.borrow_mut()(input);
        }
    }

    fn hovered_spots(&self) -> BTreeMap<NodeId, HoverSpot> {
        let Some(at) = (self.routing.primary()).and_then(|pointer| pointer.hover.map(|h| h.at))
        else {
            return BTreeMap::new();
        };
        let (followers, moving) = (&self.routing.hover_followers, &self.routing.moving);
        let followers_above = |order: usize| {
            (followers.iter().skip(order + 1))
                .filter(move |above| above.passive.area.contains(at, moving))
                .map(|above| above.passive.id)
        };
        (followers.iter().enumerate())
            .filter_map(|(order, follower)| {
                let HoverFollowerHit { passive, laid_out } = follower;
                let painted = passive.area.painted_point_at(at, moving)?;
                let inputs_above =
                    (self.routing.input_hits_above(passive.input_hits_below, at)).map(|hit| hit.id);
                let covered = (inputs_above.chain(followers_above(order)))
                    .any(|above| !self.is_within(above, passive.id));
                let spot = HoverSpot::within(painted, passive.area.rect, *laid_out);
                (!covered).then_some((passive.id, spot))
            })
            .collect()
    }

    fn is_within(&self, node: NodeId, ancestor: NodeId) -> bool {
        index_of(&self.nodes, node).is_some_and(|index| {
            (self.parents.ancestry(index)).any(|within| self.nodes[within].id == ancestor)
        })
    }
}

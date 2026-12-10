// SPDX-License-Identifier: GPL-3.0-only
use super::pointers::Pointer;
use super::{GraftInput, InputEvent, PassiveHit, View, laid_out_point};
use crate::geometry::{Point, Rect, Size};
use crate::ui::{HoverAction, HoverInput, HoverPhase, NodeId};
use std::collections::BTreeMap;
use std::rc::Rc;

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
    receiver: Option<HoverReceiver>,
}

enum HoverReceiver {
    Action(HoverAction),
    Graft {
        input: Rc<dyn GraftInput>,
        captured: bool,
    },
}

enum HoverDelivery {
    Action(HoverAction, HoverInput),
    Graft(Rc<dyn GraftInput>, InputEvent),
}

impl HoverDelivery {
    fn deliver(self) {
        match self {
            Self::Action(action, input) => action.borrow_mut()(input),
            Self::Graft(graft, event) => graft.forward(event),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct HoverSpot {
    position: Point,
    size: Size,
}

impl HoverSpot {
    fn within(painted: Point, rect: Rect, laid_out: Size) -> Self {
        Self {
            position: laid_out_point(painted, rect, laid_out),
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

    fn graft_event(self, phase: HoverPhase) -> InputEvent {
        match phase {
            HoverPhase::Entered | HoverPhase::Moved => InputEvent::Move(self.position),
            HoverPhase::Left => InputEvent::Leave,
        }
    }
}

impl FollowedHover {
    fn delivery(&self, phase: HoverPhase) -> Option<HoverDelivery> {
        Some(match self.receiver.as_ref()? {
            HoverReceiver::Action(action) => {
                HoverDelivery::Action(Rc::clone(action), self.spot.input(phase))
            }
            HoverReceiver::Graft { captured: true, .. } if phase != HoverPhase::Left => {
                return None;
            }
            HoverReceiver::Graft { input, .. } => {
                HoverDelivery::Graft(Rc::clone(input), self.spot.graft_event(phase))
            }
        })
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
        let mut followed: BTreeMap<_, _> = (self.hovered_spots().into_iter())
            .map(|(id, spot)| (id, self.followed_hover(id, spot)))
            .collect();
        let captured = self.routing.primary().and_then(Pointer::capture);
        let held = captured
            .filter(|id| !followed.contains_key(id))
            .and_then(|id| {
                let spot = self.routing.followed_hovers.spot_of(id)?;
                let index = self.tree_index.index_of(id)?;
                self.graft_input(index)
                    .map(|_| (id, self.followed_hover(id, spot)))
            });
        followed.extend(held);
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
        deliveries.into_iter().for_each(HoverDelivery::deliver);
    }

    fn followed_hover(&self, id: NodeId, spot: HoverSpot) -> FollowedHover {
        let receiver = self
            .tree_index
            .index_of(id)
            .and_then(|index| self.hover_receiver(index));
        FollowedHover { spot, receiver }
    }

    fn hover_receiver(&self, index: usize) -> Option<HoverReceiver> {
        let Some(input) = self.graft_input(index) else {
            return (self.nodes[index].hover_action.clone()).map(HoverReceiver::Action);
        };
        let captured = self.routing.primary().and_then(Pointer::capture);
        Some(HoverReceiver::Graft {
            input,
            captured: captured == Some(self.nodes[index].id),
        })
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
        self.tree_index.index_of(node).is_some_and(|index| {
            (self.parents.ancestry(index)).any(|within| self.nodes[within].id == ancestor)
        })
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use super::above::OpenAbove;
use super::culling::Culling;
use super::flight::OpenFlight;
use super::group::{OpenGroup, Playback};
use super::presence::{PresenceSlots, TransitionSpace};
use super::shared::{ViewAnchor, VisualInputs};
use super::surfaces::Resizing;
use super::{Inherited, Source, Surfaces};
use crate::geometry::{Point, Rect};
use crate::scene::Transform;
use crate::ui::{Identity, ModifierElement};
use crate::view::View;
use crate::view::output::{GroupId, GroupSlots};
use crate::view::transition::{AnimatedSteps, AnimatedVisual, VisualAppearance};

pub(in crate::view) struct OuterLayers {
    flight: Option<OpenFlight>,
    above: Option<OpenAbove>,
    presence: Option<OpenGroup>,
}

pub(in crate::view) struct Presented {
    pub visual: Option<AnimatedVisual>,
    pub transform: Transform,
    pub surfaces: Surfaces,
    pub culling: Culling,
}

#[derive(Clone, PartialEq)]
pub(in crate::view) struct PresentedLook {
    appearance: VisualAppearance,
    steps: AnimatedSteps,
    resizing: Resizing,
}

#[derive(Clone, Copy)]
pub(super) struct LaidOutRects {
    pub target: Rect,
    pub unmoved: Rect,
}

impl Presented {
    pub fn placed_at(self, position: Point) -> Self {
        Self {
            transform: self.transform.then(Transform::translation(position)),
            ..self
        }
    }

    pub fn look(&self) -> Option<PresentedLook> {
        (self.visual.as_ref()).map(|animated| PresentedLook::of(animated, self.surfaces))
    }
}

impl PresentedLook {
    pub fn of(animated: &AnimatedVisual, surfaces: Surfaces) -> Self {
        Self {
            appearance: animated.visual.appearance.clone(),
            steps: animated.steps,
            resizing: surfaces.resizing(),
        }
    }
}

impl View {
    pub(in crate::view) fn open_outer_layers(
        &mut self,
        index: usize,
        pos: Point,
        origin: Point,
        parent_transform: Transform,
        inherited: Inherited,
    ) -> (OuterLayers, Presented) {
        let around = self.routing.moving.current;
        let flight = self.open_flight(index, parent_transform);
        let target = self.laid_out_rects(index, pos).target;
        let anchor = self.anchor(index, origin, parent_transform, inherited);
        let space = anchor.space(self.viewport_origin);
        let in_slot = !self.is_island(index) && !self.painting.canvas.flattened();
        let inputs = VisualInputs {
            target,
            playback: Playback::in_slot_if(in_slot),
            composed_parent: inherited.composed_parent,
        };
        let visual = match anchor {
            Anchor::Parent(_) => self.visual_of(index, &inputs, &space),
            Anchor::Leaving(_) => {
                self.painting.holds_leaving_shared = true;
                self.visual_of(index, &inputs, &space)
            }
            Anchor::Kept(_) => self.shared_visual(index, &inputs, &space),
        };
        let above = self.open_above(index, inherited.source, parent_transform);
        let id = self.nodes[index].id;
        let (opened, presence) = match &visual {
            Some(animated) => {
                let slots = PresenceSlots::of(animated, target, &space);
                let opened = (slots.local, slots.surfaces);
                let group = match anchor {
                    Anchor::Parent(_) | Anchor::Leaving(_) => {
                        let GroupSlots { transform, opacity } = slots.slots;
                        let id = GroupId::Presence(id);
                        self.open_group(id, transform, opacity, parent_transform)
                    }
                    Anchor::Kept(anchor) => {
                        self.open_shared_presence(index, anchor, &inputs, animated, slots)
                    }
                };
                (Some(opened), Some(group))
            }
            None => (None, None),
        };
        let still = self.routing.moving.current == around && above.is_none() && flight.is_none();
        let presented = Presented {
            transform: opened.map_or(parent_transform, |(local, _)| parent_transform.then(local)),
            surfaces: opened.map_or(Surfaces::STILL, |(_, surfaces)| surfaces),
            culling: inherited.culling.while_still(still),
            visual,
        };
        let outer = OuterLayers {
            flight,
            above,
            presence,
        };
        (outer, presented)
    }

    pub(in crate::view) fn close_outer_layers(&mut self, outer: OuterLayers) {
        if let Some(open) = outer.presence {
            self.close_group(open);
        }
        if let Some(open) = outer.above {
            self.close_above(open);
        }
        if let Some(open) = outer.flight {
            self.close_flight(open);
        }
    }

    pub(super) fn laid_out_rects(&self, index: usize, pos: Point) -> LaidOutRects {
        let offset = self.layout[index].offset;
        let placed = pos.offset(offset.x, offset.y);
        let animated =
            (self.nodes[index].modifier.iter()).fold(placed, |position, element| match element {
                ModifierElement::AnimatedOffset(animation) => {
                    let peeked = animation.peek();
                    position.offset(peeked.x, peeked.y)
                }
                _ => position,
            });
        let size = self.layout[index].size;
        let at = |position: Point| Rect::new(position.x, position.y, size.width, size.height);
        LaidOutRects {
            target: at(animated),
            unmoved: at(placed),
        }
    }

    pub(super) fn is_island(&self, index: usize) -> bool {
        (self.nodes[index].modifier.iter())
            .any(|element| matches!(element, ModifierElement::Island(_)))
    }

    fn anchor(
        &self,
        index: usize,
        origin: Point,
        parent_transform: Transform,
        inherited: Inherited,
    ) -> Anchor {
        let in_view = || ViewAnchor {
            parent: parent_transform,
            group: self.routing.moving.current,
            resting: self.routing.moving.at_rest(parent_transform),
            laid_out: inherited.laid_out,
        };
        match (self.nodes[index].identity, inherited.source) {
            (Identity::Shared { .. }, Source::Composition) => Anchor::Kept(in_view()),
            (Identity::Shared { .. }, Source::Leaving) => Anchor::Leaving(in_view()),
            (Identity::InParent, _) => Anchor::Parent(origin),
        }
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Parent(Point),
    Kept(ViewAnchor),
    Leaving(ViewAnchor),
}

impl Anchor {
    fn space(&self, viewport: Point) -> TransitionSpace {
        match self {
            Self::Parent(origin) => TransitionSpace::in_parent(*origin),
            Self::Kept(anchor) | Self::Leaving(anchor) => anchor.space(viewport),
        }
    }
}

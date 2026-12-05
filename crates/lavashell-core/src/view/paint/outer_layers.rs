// SPDX-License-Identifier: GPL-3.0-only
use super::above::OpenAbove;
use super::flight::OpenFlight;
use super::group::{OpenGroup, Playback};
use super::presence::TransitionSpace;
use super::surfaces::Resizing;
use super::{Inherited, Surfaces};
use crate::geometry::{Point, Rect};
use crate::scene::Transform;
use crate::ui::{Identity, ModifierElement};
use crate::view::View;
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
}

#[derive(PartialEq)]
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
        self.visual.as_ref().map(|animated| PresentedLook {
            appearance: animated.visual.appearance.clone(),
            steps: animated.steps,
            resizing: self.surfaces.resizing(),
        })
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
        let flight = self.open_flight(index, parent_transform);
        let target = self.laid_out_rects(index, pos).target;
        let space = self.transition_space(index, origin, parent_transform, inherited.laid_out);
        let playback = Playback::in_slot_if(!self.is_island(index));
        let visual = self.visual(
            index,
            space.relative(target),
            playback,
            inherited.composed_parent,
        );
        let above = self.open_above(index, inherited.source, parent_transform);
        let id = self.nodes[index].id;
        let (opened, presence) = match &visual {
            Some(animated) => {
                let (opened, group) =
                    self.open_presence(id, animated, target, &space, parent_transform);
                (Some(opened), Some(group))
            }
            None => (None, None),
        };
        let presented = Presented {
            transform: opened.as_ref().map_or(parent_transform, |opened| {
                parent_transform.then(opened.local)
            }),
            surfaces: (opened.as_ref()).map_or(Surfaces::STILL, |opened| opened.surfaces),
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

    fn transition_space(
        &self,
        index: usize,
        origin: Point,
        parent_transform: Transform,
        laid_out: Point,
    ) -> TransitionSpace {
        match self.nodes[index].identity {
            Identity::Shared { .. } => {
                let resting = self.routing.moving.at_rest(parent_transform);
                TransitionSpace::in_view(resting, laid_out, self.viewport_origin)
            }
            Identity::InParent => TransitionSpace::in_parent(origin),
        }
    }
}

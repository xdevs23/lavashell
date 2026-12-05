// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use super::hover_followers::HoverSpot;
use super::layout::Visibility;
use super::paint::{Inherited, Source};
use crate::animation::{Animation, AnimationError, Motion, MotionSpec};
use crate::effects::HoverEffectInput;
use crate::geometry::Rect;
use crate::reactive::State;
use crate::scene::Drawing;
use crate::shape::{RoundedRect, Shape};
use crate::ui::NodeId;
use crate::units::Fraction;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct HoverEffectStates {
    nodes: BTreeMap<NodeId, HoverEffectState>,
}

impl HoverEffectStates {
    pub fn forget(&mut self, gone: &BTreeSet<NodeId>) {
        self.nodes.retain(|id, _| !gone.contains(id));
    }

    pub fn show_on(&self, id: NodeId) -> bool {
        self.nodes.get(&id).is_some_and(|state| {
            state.hovered.peek().is_some()
                || (state.presences.iter())
                    .any(|presence| presence.shown || presence.animation.is_running())
        })
    }
}

struct HoverEffectState {
    hovered: State<Option<HoverSpot>>,
    shown_at: Option<HoverSpot>,
    presences: Vec<Presence>,
}

struct Presence {
    animation: Animation<f64>,
    shown: bool,
}

impl HoverEffectState {
    fn new() -> Self {
        Self {
            hovered: State::new(None),
            shown_at: None,
            presences: Vec::new(),
        }
    }

    fn follow_hover(
        &mut self,
        ordinal: usize,
        shown: bool,
        spec: MotionSpec,
        motion: &Motion,
    ) -> Result<Fraction, AnimationError> {
        while self.presences.len() <= ordinal {
            let animation = motion.animation(0.0)?;
            self.presences.push(Presence {
                animation,
                shown: false,
            });
        }
        let presence = &mut self.presences[ordinal];
        if presence.shown != shown {
            let target = if shown { 1.0 } else { 0.0 };
            presence.animation.animate_to(target, spec)?;
            presence.shown = shown;
        }
        self.presence(ordinal)
    }

    fn presence(&self, ordinal: usize) -> Result<Fraction, AnimationError> {
        let shown = (self.presences.get(ordinal))
            .map_or(0.0, |presence| presence.animation.get().clamp(0.0, 1.0));
        Fraction::try_new(shown).map_err(AnimationError::Value)
    }
}

impl View {
    pub(super) fn show_hovered_effects(&mut self) {
        let followed = &self.routing.followed_hovers;
        for (id, state) in &mut self.painting.hover_effects.nodes {
            state.hovered.set_if_changed(followed.spot_of(*id));
        }
    }

    pub(super) fn release_hidden_hover_effects(&mut self) {
        let hidden: BTreeSet<_> = (self.nodes.iter().zip(&self.layout))
            .filter(|(_, layout)| layout.visibility == Visibility::Hidden)
            .map(|(node, _)| node.id)
            .collect();
        self.painting.hover_effects.forget(&hidden);
    }

    pub(super) fn paint_hover_effects(&mut self, index: usize, rect: Rect, inherited: Inherited) {
        let node = &self.nodes[index];
        if node.hover_effects.is_empty() {
            return;
        }
        let effects = node.hover_effects.clone();
        let states = &mut self.painting.hover_effects.nodes;
        let state = match inherited.source {
            Source::Composition => states.entry(node.id).or_insert_with(HoverEffectState::new),
            Source::Leaving => match states.get_mut(&node.id) {
                Some(state) => state,
                None => return,
            },
        };
        let hovered = state.hovered.get();
        state.shown_at = hovered.or(state.shown_at);
        let Some(spot) = state.shown_at else {
            return;
        };
        let pointer = spot.scaled_to(rect.size());
        for (ordinal, painted) in effects.iter().enumerate() {
            let presence = match inherited.source {
                Source::Composition => {
                    let spec = painted.effect.presence_motion();
                    state.follow_hover(ordinal, hovered.is_some(), spec, &self.motion)
                }
                Source::Leaving => state.presence(ordinal),
            };
            let presence = match presence {
                Ok(presence) => presence,
                Err(error) => {
                    self.failures.fail_paint(inherited.composed_parent, error);
                    continue;
                }
            };
            if presence > Fraction::ZERO {
                let shape = Shape::from(RoundedRect::new(
                    Rect::from_size(rect.size()),
                    painted.corners,
                ));
                let commands = self.painting.canvas.commands();
                let mut drawing = Drawing::new(commands, rect, &painted.context);
                (painted.effect).paint(
                    &mut drawing,
                    &shape,
                    HoverEffectInput { pointer, presence },
                );
            }
        }
    }
}

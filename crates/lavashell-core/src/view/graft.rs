// SPDX-License-Identifier: GPL-3.0-only
mod answer;
mod boxes;
mod followers;
mod inbox;
mod keys;
mod reply;

pub use answer::InputAnswer;
pub(super) use boxes::GraftBox;
pub(super) use followers::GraftFollowers;
pub use inbox::{GraftDelivery, GraftInbox};
pub(super) use keys::ForwardedKeys;
use reply::ToHost;
pub(super) use reply::{FromWindow, Reply};

use super::focus::FocusSource;
use super::paint::graft::grafted_namespace;
use super::pointers::PointerSample;
use super::{InputEvent, TouchSample, View, ViewKey};
use crate::geometry::{Point, Viewport};
use crate::keyboard::Key;
use crate::scene::tree::NamespaceId;
use crate::ui::{NodeId, NodeKind, PointerPhase};
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraftNode {
    pub namespace: NamespaceId,
    pub scale_x: f64,
    pub scale_y: f64,
}

pub trait GraftInput {
    fn forward(&self, event: InputEvent);

    fn offer(&self, event: InputEvent, ticket: BubbleTicket);
}

#[derive(Debug)]
pub struct BubbleTicket {
    issuer: ViewKey,
    graft: NodeId,
    unanswered: Unanswered,
    host: Option<Box<BubbleTicket>>,
}

#[derive(Debug)]
pub enum InputOutcome {
    Handled,
    Unhandled(Option<BubbleTicket>),
    Forwarded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the bubble ticket was issued by another view")]
pub struct ForeignBubbleTicket;

#[derive(Debug)]
enum Unanswered {
    Keyboard(InputEvent),
    Wheel(Point),
    Context(Point),
}

impl PointerSample {
    fn forwarded(self, phase: PointerPhase, at: Point) -> InputEvent {
        match (self, phase) {
            (Self::Primary(_), PointerPhase::Pressed) => InputEvent::Press(at),
            (Self::Primary(_), PointerPhase::Moved) => InputEvent::Move(at),
            (Self::Primary(_), PointerPhase::Released) => InputEvent::Release(at),
            (_, PointerPhase::Cancelled) => self.cancellation(),
            (Self::Touch(touch), PointerPhase::Pressed) => {
                InputEvent::TouchDown(TouchSample { at, ..touch })
            }
            (Self::Touch(touch), PointerPhase::Moved) => {
                InputEvent::TouchMove(TouchSample { at, ..touch })
            }
            (Self::Touch(touch), PointerPhase::Released) => {
                InputEvent::TouchUp(TouchSample { at, ..touch })
            }
        }
    }

    pub(super) fn cancellation(self) -> InputEvent {
        match self {
            Self::Primary(_) => InputEvent::CancelPointer,
            Self::Touch(touch) => InputEvent::TouchCancel(touch.id),
        }
    }
}

impl View {
    pub fn offer_input(&mut self, input: InputEvent, ticket: BubbleTicket) -> InputOutcome {
        let mut reply = ToHost::holding(ticket);
        self.handle(input, None, &mut reply);
        self.finish_handling();
        reply.outcome()
    }

    pub fn bubble_unhandled(
        &mut self,
        ticket: BubbleTicket,
    ) -> Result<InputOutcome, ForeignBubbleTicket> {
        if ticket.issuer != self.key {
            return Err(ForeignBubbleTicket);
        }
        self.sanitize_interactions();
        let handled =
            self.tree_index
                .index_of(ticket.graft)
                .is_some_and(|graft| match &ticket.unanswered {
                    Unanswered::Keyboard(input) => self.resume_keyboard_input(graft, input),
                    Unanswered::Wheel(delta) => self.resume_wheel(graft, *delta),
                    Unanswered::Context(at) => self.resume_context(graft, *at),
                });
        self.sanitize_interactions();
        self.finish_handling();
        Ok(if handled {
            InputOutcome::Handled
        } else {
            InputOutcome::Unhandled(ticket.host.map(|host| *host))
        })
    }

    #[must_use]
    pub fn graft_viewports(&self) -> BTreeMap<NamespaceId, Viewport> {
        let density = self.density.get();
        (self.routing.graft_boxes.iter())
            .filter_map(|graft| {
                let index = self.tree_index.index_of(graft.id())?;
                let namespace = grafted_namespace(&self.nodes[index])?;
                Some((namespace, Viewport::new(graft.laid_out(), density)))
            })
            .collect()
    }

    #[must_use]
    pub fn key(&self) -> &ViewKey {
        &self.key
    }

    pub fn grafts(&self) -> impl Iterator<Item = NamespaceId> + '_ {
        self.painting.graft_showing.namespaces()
    }

    #[must_use]
    pub fn graft_nodes(&self) -> &BTreeMap<NodeId, GraftNode> {
        &self.accessibility.grafts
    }

    pub fn grafted_namespaces(&self) -> impl Iterator<Item = NamespaceId> + '_ {
        self.tree_index
            .grafts()
            .iter()
            .filter_map(|&index| grafted_namespace(&self.nodes[index]))
    }

    pub fn focus_graft(&mut self, namespace: NamespaceId) -> bool {
        let Some(index) = self
            .tree_index
            .grafts()
            .iter()
            .copied()
            .find(|&index| grafted_namespace(&self.nodes[index]) == Some(namespace))
        else {
            return false;
        };
        let id = self.nodes[index].id;
        self.accessibility_reveal(index);
        self.move_focus_with_source(id, FocusSource::Assistive);
        self.redraw = true;
        self.finish_input();
        self.refresh_accessibility();
        true
    }

    pub fn reveal_graft(&mut self, namespace: NamespaceId) -> bool {
        let Some(index) = self
            .tree_index
            .grafts()
            .iter()
            .copied()
            .find(|&index| grafted_namespace(&self.nodes[index]) == Some(namespace))
        else {
            return false;
        };
        self.accessibility_reveal(index);
        self.redraw = true;
        self.finish_input();
        self.refresh_accessibility();
        true
    }

    #[must_use]
    pub fn focused_graft(&self) -> Option<NamespaceId> {
        let index = self.tree_index.index_of(self.focused_graft_node()?)?;
        grafted_namespace(&self.nodes[index])
    }

    pub(super) fn finish_handling(&mut self) {
        self.follow_hover();
        self.follow_grafts();
        self.finish_input();
    }

    pub(super) fn graft_input(&self, index: usize) -> Option<Rc<dyn GraftInput>> {
        match &self.nodes[index].kind {
            NodeKind::Graft { input, .. } => Some(Rc::clone(input)),
            _ => None,
        }
    }

    pub(super) fn offer_keyboard_to_graft(
        &mut self,
        index: usize,
        input: &InputEvent,
        reply: &mut dyn Reply,
    ) -> bool {
        let Some(graft) = self.graft_input(index) else {
            return false;
        };
        if let Some(key) = input.pressed_key() {
            self.routing.forwarded_keys.press(key, self.nodes[index].id);
        }
        let ticket = self.ticket(index, Unanswered::Keyboard(input.clone()), reply);
        graft.offer(input.clone(), ticket);
        true
    }

    pub(super) fn offer_wheel_to_graft(
        &self,
        index: usize,
        at: Point,
        delta: Point,
        reply: &mut dyn Reply,
    ) -> bool {
        let Some((graft, placed)) = self.placed_graft(index) else {
            return false;
        };
        let moving = &self.routing.moving;
        let event = InputEvent::Scroll {
            at: placed.point(at, moving),
            delta: placed.delta(at, delta, moving),
        };
        graft.offer(event, self.ticket(index, Unanswered::Wheel(delta), reply));
        true
    }

    pub(super) fn offer_context_to_graft(
        &self,
        index: usize,
        at: Point,
        reply: &mut dyn Reply,
    ) -> bool {
        let Some((graft, placed)) = self.placed_graft(index) else {
            return false;
        };
        let event = InputEvent::Context(placed.point(at, &self.routing.moving));
        graft.offer(event, self.ticket(index, Unanswered::Context(at), reply));
        true
    }

    pub(super) fn forward_pointer_to_graft(
        &self,
        graft: &dyn GraftInput,
        node: NodeId,
        sample: PointerSample,
        phase: PointerPhase,
    ) {
        let event = match self.graft_box(node) {
            Some(placed) => {
                sample.forwarded(phase, placed.point(sample.at(), &self.routing.moving))
            }
            None => sample.cancellation(),
        };
        graft.forward(event);
    }

    pub(super) fn release_key_at_graft(&mut self, key: Key) {
        let pressed_on = self.routing.forwarded_keys.release(key);
        let graft = pressed_on.and_then(|graft| self.tree_index.index_of(graft));
        if let Some(input) = graft.and_then(|graft| self.graft_input(graft)) {
            input.forward(InputEvent::KeyRelease(key));
        }
    }

    fn ticket(&self, index: usize, unanswered: Unanswered, reply: &mut dyn Reply) -> BubbleTicket {
        BubbleTicket {
            issuer: self.key.clone(),
            graft: self.nodes[index].id,
            unanswered,
            host: reply.carry_host_ticket(),
        }
    }

    fn placed_graft(&self, index: usize) -> Option<(Rc<dyn GraftInput>, &GraftBox)> {
        Some((
            self.graft_input(index)?,
            self.graft_box(self.nodes[index].id)?,
        ))
    }

    fn graft_box(&self, node: NodeId) -> Option<&GraftBox> {
        (self.routing.graft_boxes.iter()).find(|graft| graft.id() == node)
    }
}

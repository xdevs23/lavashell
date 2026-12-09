// SPDX-License-Identifier: GPL-3.0-only
use super::{Contender, Effect, Event, Press, Recognizer, Verdict};
use crate::ui::{NodeId, PointerPhase};
use crate::view::pointers::PointerSample;
use crate::view::{GraftInput, View};
use std::rc::Rc;

pub(super) struct Graft {
    node: NodeId,
    input: Rc<dyn GraftInput>,
    yields_to_moving_scroll: bool,
    pressed: Option<PointerSample>,
}

pub(super) fn declared(view: &View, press: &Press) -> Option<Box<dyn Recognizer>> {
    let input = view.graft_input(press.index).filter(|_| press.innermost)?;
    let yields_to_moving_scroll = (view.parents.ancestry(press.index))
        .skip(1)
        .any(|ancestor| view.scroll_moves(ancestor));
    Some(Box::new(Graft {
        node: press.node,
        input,
        yields_to_moving_scroll,
        pressed: None,
    }))
}

impl Recognizer for Graft {
    fn node(&self) -> NodeId {
        self.node
    }

    fn contender(&self) -> Contender {
        Contender::Graft
    }

    fn offer(&mut self, _: PointerSample, event: Event) -> Verdict {
        match event {
            Event::Press(_) if !self.yields_to_moving_scroll => Verdict::AcceptWithNode,
            Event::Press(_) | Event::Move(_) | Event::Release { .. } | Event::Peer => Verdict::Wait,
        }
    }

    fn run(&mut self, _: PointerSample, event: Event) -> Vec<Effect> {
        let (sample, phase) = match event {
            Event::Press(sample) => (sample, PointerPhase::Pressed),
            Event::Move(sample) => (sample, PointerPhase::Moved),
            Event::Release { sample, .. } => (sample, PointerPhase::Released),
            Event::Peer => return Vec::new(),
        };
        self.pressed = (phase != PointerPhase::Released).then_some(sample);
        let (node, input) = (self.node, Rc::clone(&self.input));
        vec![Box::new(move |view: &mut View| {
            view.forward_pointer_to_graft(input.as_ref(), node, sample, phase);
        })]
    }

    fn cancel(&mut self) -> Vec<Effect> {
        let Some(sample) = self.pressed.take() else {
            return Vec::new();
        };
        let input = Rc::clone(&self.input);
        vec![Box::new(move |_: &mut View| {
            input.forward(sample.cancellation());
        })]
    }
}

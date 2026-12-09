// SPDX-License-Identifier: GPL-3.0-only
use super::{Contender, Effect, Event, Press, Recognizer, Verdict, accept_along};
use crate::geometry::Axis;
use crate::ui::{NodeId, PointerId};
use crate::units::{Dp, DpPerSecond};
use crate::view::View;
use crate::view::pointers::PointerSample;
use std::cell::RefCell;
use std::rc::Rc;
use velocity::VelocityTracker;

mod velocity;

pub(super) struct Scroll {
    node: NodeId,
    axis: Axis,
    slop: Dp,
    pointer: PointerId,
    winners: Rc<RefCell<Vec<PointerId>>>,
    from: Option<Dp>,
    caught: bool,
    challenges_graft: bool,
    velocity: VelocityTracker,
}

pub(super) fn declared(view: &View, press: &Press) -> Option<Box<dyn Recognizer>> {
    Scroll::pressed(view, press, Rc::default()).map(|scroll| Box::new(scroll) as _)
}

impl Scroll {
    fn pressed(view: &View, press: &Press, winners: Rc<RefCell<Vec<PointerId>>>) -> Option<Self> {
        let axis = view.nodes[press.index].scroll_axis()?;
        let overflows =
            (view.scroll_maximum(press.index)).is_some_and(|maximum| maximum > Dp::ZERO);
        if !press.sample.kind().drags_content() || !overflows {
            return None;
        }
        let caught = view.scroll_moves(press.index);
        Some(Scroll {
            node: press.node,
            axis,
            slop: press.slop,
            pointer: press.pointer(),
            winners,
            from: caught.then(|| axis.coordinate(press.sample.at())),
            caught,
            challenges_graft: press.over_graft,
            velocity: VelocityTracker::default(),
        })
    }

    fn track(&mut self, event: Event) {
        let sample = match event {
            Event::Press(sample) | Event::Move(sample) => sample,
            Event::Release { .. } | Event::Peer => return,
        };
        if let Some(time) = sample.time() {
            self.velocity.add(time, self.axis.coordinate(sample.at()));
        }
    }

    fn drag(&mut self, press: PointerSample, sample: PointerSample) -> Vec<Effect> {
        let took_over = {
            let mut winners = self.winners.borrow_mut();
            let joins = !winners.contains(&self.pointer);
            let took_over = joins && !winners.is_empty();
            if joins {
                winners.push(self.pointer);
            }
            took_over
        };
        let at = self.axis.coordinate(sample.at());
        let moved = self.axis.signed_distance(press.at(), sample.at());
        let from = match self.from {
            Some(from) => from,
            None if took_over => at,
            None if moved.abs() > self.slop => {
                self.axis.coordinate(press.at()) + self.slop * moved.get().signum()
            }
            None => return Vec::new(),
        };
        self.from = Some(at);
        if !self.drives() {
            return Vec::new();
        }
        let (node, delta) = (self.node, from - at);
        vec![Box::new(move |view: &mut View| {
            view.drag_scroll(node, delta);
        })]
    }

    fn lift(&mut self, velocity: DpPerSecond) -> Vec<Effect> {
        let drove = self.drives();
        self.winners
            .borrow_mut()
            .retain(|pointer| *pointer != self.pointer);
        let scrolled = self.from.take().is_some();
        if !(drove && scrolled && self.winners.borrow().is_empty()) {
            return Vec::new();
        }
        let node = self.node;
        vec![Box::new(move |view: &mut View| {
            view.release_scroll(node, velocity);
        })]
    }

    fn drives(&self) -> bool {
        self.winners.borrow().last() == Some(&self.pointer)
    }
}

impl Recognizer for Scroll {
    fn node(&self) -> NodeId {
        self.node
    }

    fn contender(&self) -> Contender {
        Contender::Scroll
    }

    fn joined_by(&self, view: &View, press: &Press) -> Option<Box<dyn Recognizer>> {
        if self.node != press.node {
            return None;
        }
        Scroll::pressed(view, press, self.winners.clone()).map(|joined| Box::new(joined) as _)
    }

    fn challenge(&mut self) -> bool {
        self.challenges_graft
    }

    fn offer(&mut self, press: PointerSample, event: Event) -> Verdict {
        self.track(event);
        match event {
            Event::Press(_) if self.caught => Verdict::Accept,
            Event::Press(_) | Event::Move(_) | Event::Release { .. } | Event::Peer => {
                accept_along(self.axis, self.slop, press, event)
            }
        }
    }

    fn run(&mut self, press: PointerSample, event: Event) -> Vec<Effect> {
        self.track(event);
        match event {
            Event::Press(_) if self.caught => {
                self.winners.borrow_mut().push(self.pointer);
                let node = self.node;
                vec![Box::new(move |view: &mut View| view.arrest_scroll(node))]
            }
            Event::Move(sample) => self.drag(press, sample),
            Event::Release { sample, .. } => {
                let velocity = (sample.time()).map_or(DpPerSecond::ZERO, |lift| {
                    self.velocity.velocity_at_lift(lift)
                });
                self.lift(velocity)
            }
            Event::Press(_) | Event::Peer => Vec::new(),
        }
    }

    fn cancel(&mut self) -> Vec<Effect> {
        self.lift(DpPerSecond::ZERO)
    }
}

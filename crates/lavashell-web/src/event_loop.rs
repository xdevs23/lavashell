// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use alarm::Alarm;
use lavashell_actor::{EventLoop, Flow, TimedEventLoop, TimedFlow, Timeout};
use lavashell_error_chain::message_chain;
use lavashell_web_host::{DrainPlan, TurnQueue, TurnRest};
use send_wrapper::SendWrapper;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::Window;

mod alarm;

pub struct BrowserEventLoop(Rc<ScheduledTurns>);

struct ScheduledTurns {
    window: Window,
    queue: RefCell<TurnQueue>,
    slots: RefCell<Vec<TurnSlot>>,
}

enum TurnSlot {
    Scheduled { turns: Option<Turns>, alarm: Alarm },
    Ended,
}

enum Turns {
    Untimed(Box<dyn FnMut() -> Flow>),
    Timed(Box<dyn FnMut() -> TimedFlow>),
}

#[derive(Debug, thiserror::Error)]
enum TurnFailure {
    #[error("a waiting turn misses its deadline because its timeout cannot start")]
    StartTimeout(#[source] JsException),
}

impl BrowserEventLoop {
    pub fn new() -> Result<Self, WebPlatformError> {
        let window = web_sys::window().ok_or(WebPlatformError::NoWindow)?;
        Ok(Self(Rc::new(ScheduledTurns {
            window,
            queue: RefCell::default(),
            slots: RefCell::default(),
        })))
    }

    fn add(&self, turns: Turns) -> Arc<dyn Fn() + Send + Sync> {
        let position = self.0.queue.borrow_mut().add();
        let rung = Rc::downgrade(&self.0);
        let alarm = Alarm::new(&self.0.window, move || wake(&rung, position));
        self.0.slots.borrow_mut().push(TurnSlot::Scheduled {
            turns: Some(turns),
            alarm,
        });
        let woken = SendWrapper::new(Rc::downgrade(&self.0));
        Arc::new(move || wake(&woken, position))
    }
}

fn wake(turns: &Weak<ScheduledTurns>, position: usize) {
    if let Some(turns) = turns.upgrade() {
        turns.wake(position);
    }
}

impl ScheduledTurns {
    fn wake(self: &Rc<Self>, position: usize) {
        let plan = self.queue.borrow_mut().wake(position);
        if plan == DrainPlan::AlreadyQueued {
            return;
        }
        let turns = Rc::downgrade(self);
        let drain = Closure::once_into_js(move || {
            if let Some(turns) = turns.upgrade() {
                turns.take_woken_turns();
            }
        });
        self.window.queue_microtask(drain.unchecked_ref());
    }

    fn take_woken_turns(self: &Rc<Self>) {
        loop {
            let woken = self.queue.borrow_mut().next_woken();
            let Some(position) = woken else {
                break;
            };
            self.take_turn(position);
        }
    }

    fn take_turn(self: &Rc<Self>, position: usize) {
        let started = (self.slots.borrow_mut().get_mut(position)).and_then(TurnSlot::start);
        let Some(mut turns) = started else {
            return;
        };
        let flow = turns.take();
        let rest = self.queue.borrow_mut().rest(position, flow);
        let failed =
            (self.slots.borrow_mut().get_mut(position)).and_then(|slot| slot.finish(turns, rest));
        if let Some(failure) = failed {
            log::warn!("{}", message_chain(failure));
        }
    }
}

impl TurnSlot {
    fn start(&mut self) -> Option<Turns> {
        match self {
            Self::Scheduled { turns, alarm } => {
                alarm.disarm();
                turns.take()
            }
            Self::Ended => None,
        }
    }

    fn finish(&mut self, turns: Turns, rest: TurnRest) -> Option<TurnFailure> {
        if rest == TurnRest::Stop {
            *self = Self::Ended;
            return None;
        }
        let Self::Scheduled {
            turns: resting,
            alarm,
        } = self
        else {
            return None;
        };
        *resting = Some(turns);
        match rest {
            TurnRest::Wait | TurnRest::Stop => None,
            TurnRest::ArmTimeout(milliseconds) => (alarm.arm_milliseconds(milliseconds))
                .err()
                .map(TurnFailure::StartTimeout),
        }
    }
}

impl Turns {
    fn take(&mut self) -> TimedFlow {
        match self {
            Self::Untimed(take_turn) => match take_turn() {
                Flow::Continue => TimedFlow::Wait(Timeout::Unbounded),
                Flow::Stop => TimedFlow::Stop,
            },
            Self::Timed(take_turn) => take_turn(),
        }
    }
}

impl EventLoop for BrowserEventLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync> {
        self.add(Turns::Untimed(take_turn))
    }
}

impl TimedEventLoop for BrowserEventLoop {
    fn add_timed_turns(
        &self,
        take_turn: Box<dyn FnMut() -> TimedFlow>,
    ) -> Arc<dyn Fn() + Send + Sync> {
        self.add(Turns::Timed(take_turn))
    }
}

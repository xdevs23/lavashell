// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{
    Clock, EventLoop, Flow, SteppedClock, TimedEventLoop, TimedFlow, Timeout, lock_ignoring_poison,
};
use lavashell_enum_values::enum_with_values;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::iter;
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Turns {
    Untimed(Box<dyn FnMut() -> Flow>),
    Timed(Box<dyn FnMut() -> TimedFlow>),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    pub(crate) enum WakeOrder {
        FirstWokenFirst,
        LastWokenFirst,
    }

    pub(crate) const ALL;
}

pub(crate) struct SteppedEventLoop {
    clock: SteppedClock,
    order: WakeOrder,
    slots: RefCell<Vec<Option<Turns>>>,
    woken: Arc<Mutex<VecDeque<usize>>>,
    alarms: RefCell<BTreeSet<(Duration, usize)>>,
}

impl SteppedEventLoop {
    pub(crate) fn new(clock: SteppedClock, order: WakeOrder) -> Self {
        Self {
            clock,
            order,
            slots: RefCell::default(),
            woken: Arc::default(),
            alarms: RefCell::default(),
        }
    }

    pub(crate) fn run_until_idle(&self) {
        while self.take_woken_turn().is_some() {}
    }

    pub(crate) fn next_alarm(&self) -> Option<Duration> {
        self.alarms.borrow().first().map(|&(time, _)| time)
    }

    pub(crate) fn ring_next_alarm(&self) -> Option<Duration> {
        let (time, position) = self.alarms.borrow_mut().pop_first()?;
        self.clock.advance_to(time);
        self.wake(position);
        self.run_until_idle();
        Some(time)
    }

    pub(crate) fn woken_turns(&self) -> usize {
        lock_ignoring_poison(&self.woken).len()
    }

    pub(crate) fn turns_left(&self) -> usize {
        self.slots.borrow().iter().flatten().count()
    }

    fn add(&self, turns: Turns) -> Arc<dyn Fn() + Send + Sync> {
        let mut slots = self.slots.borrow_mut();
        let position = slots.len();
        slots.push(Some(turns));
        let woken = Arc::clone(&self.woken);
        Arc::new(move || lock_ignoring_poison(&woken).push_back(position))
    }

    fn wake(&self, position: usize) {
        lock_ignoring_poison(&self.woken).push_back(position);
    }

    pub(crate) fn take_woken_turn(&self) -> Option<()> {
        let mut woken = || {
            let mut woken = lock_ignoring_poison(&self.woken);
            match self.order {
                WakeOrder::FirstWokenFirst => woken.pop_front(),
                WakeOrder::LastWokenFirst => woken.pop_back(),
            }
        };
        iter::from_fn(&mut woken).find_map(|position| self.take_turn(position))
    }

    fn take_turn(&self, position: usize) -> Option<()> {
        let turns = self.slots.borrow_mut().get_mut(position)?.take()?;
        (self.alarms.borrow_mut()).retain(|&(_, armed)| armed != position);
        let kept = match turns {
            Turns::Untimed(mut take_turn) => {
                (take_turn() == Flow::Continue).then_some(Turns::Untimed(take_turn))
            }
            Turns::Timed(mut take_turn) => match take_turn() {
                TimedFlow::Stop => None,
                TimedFlow::Wait(timeout) => {
                    self.arm(position, timeout);
                    Some(Turns::Timed(take_turn))
                }
            },
        };
        if let Some(slot) = self.slots.borrow_mut().get_mut(position) {
            *slot = kept;
        }
        Some(())
    }

    fn arm(&self, position: usize, timeout: Timeout) {
        match timeout {
            Timeout::Unbounded => {}
            Timeout::Passed => self.wake(position),
            Timeout::After(left) => {
                (self.alarms.borrow_mut()).extend([(self.clock.now() + left, position)]);
            }
        }
    }
}

impl EventLoop for SteppedEventLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync> {
        self.add(Turns::Untimed(take_turn))
    }
}

impl TimedEventLoop for SteppedEventLoop {
    fn add_timed_turns(
        &self,
        take_turn: Box<dyn FnMut() -> TimedFlow>,
    ) -> Arc<dyn Fn() + Send + Sync> {
        self.add(Turns::Timed(take_turn))
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{
    Activity, Clock, SteppedClock, Waiter, lock_ignoring_poison, wait_ignoring_poison,
};
use std::mem;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
pub(crate) struct VirtualClock {
    time: SteppedClock,
    receivers: Arc<Receivers>,
}

#[derive(Default)]
struct Receivers {
    busy: Mutex<usize>,
    idle: Condvar,
}

struct ReceiverActivity {
    receivers: Arc<Receivers>,
    busy: bool,
}

impl VirtualClock {
    pub(crate) fn advance_to(&self, time: Duration) {
        self.time.advance_to(time);
    }

    pub(crate) fn next_deadline_when_idle(&self) -> Option<Duration> {
        let busy = lock_ignoring_poison(&self.receivers.busy);
        let _idle = wait_ignoring_poison(&self.receivers.idle, busy, |busy| *busy > 0);
        self.time.next_deadline()
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> Duration {
        self.time.now()
    }

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter> {
        self.time.waiter(wake)
    }

    fn activity(&self) -> Option<Box<dyn Activity>> {
        self.receivers.begin();
        Some(Box::new(ReceiverActivity {
            receivers: Arc::clone(&self.receivers),
            busy: true,
        }))
    }
}

impl Activity for ReceiverActivity {
    fn work(&mut self) {
        if !mem::replace(&mut self.busy, true) {
            self.receivers.begin();
        }
    }

    fn rest(&mut self) {
        if mem::replace(&mut self.busy, false) {
            self.receivers.end();
        }
    }
}

impl Drop for ReceiverActivity {
    fn drop(&mut self) {
        self.rest();
    }
}

impl Receivers {
    fn begin(&self) {
        *lock_ignoring_poison(&self.busy) += 1;
    }

    fn end(&self) {
        let mut busy = lock_ignoring_poison(&self.busy);
        *busy -= 1;
        if *busy == 0 {
            self.idle.notify_all();
        }
    }
}

#[cfg(test)]
mod tests;

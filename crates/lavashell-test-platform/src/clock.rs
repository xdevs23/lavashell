// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Activity, Clock, SteppedClock, Timeout, Waiter, lock_ignoring_poison};
use lavashell_ids::UniqueId;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

#[derive(Clone, Default)]
pub(crate) struct VirtualClock {
    time: SteppedClock,
    deadlines: Arc<Mutex<Vec<(UniqueId, Duration)>>>,
    receivers: Arc<Receivers>,
}

struct TrackedWaiter {
    waiter: Box<dyn Waiter>,
    id: UniqueId,
    deadlines: Arc<Mutex<Vec<(UniqueId, Duration)>>>,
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
        let _idle = (self.receivers.idle.wait_while(busy, |busy| *busy > 0))
            .unwrap_or_else(PoisonError::into_inner);
        (lock_ignoring_poison(&self.deadlines).iter())
            .map(|(_, deadline)| *deadline)
            .min()
    }
}

impl Clock for VirtualClock {
    fn now(&self) -> Duration {
        self.time.now()
    }

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter> {
        let id = UniqueId::new();
        let woken = id.clone();
        let deadlines = Arc::clone(&self.deadlines);
        let wake_and_forget = Arc::new(move || {
            TrackedWaiter::forget_deadline(&mut lock_ignoring_poison(&deadlines), &woken);
            wake();
        });
        Box::new(TrackedWaiter {
            waiter: self.time.waiter(wake_and_forget),
            id,
            deadlines: Arc::clone(&self.deadlines),
        })
    }

    fn activity(&self) -> Option<Box<dyn Activity>> {
        self.receivers.begin();
        Some(Box::new(ReceiverActivity {
            receivers: Arc::clone(&self.receivers),
            busy: true,
        }))
    }
}

impl TrackedWaiter {
    fn forget_deadline(deadlines: &mut Vec<(UniqueId, Duration)>, id: &UniqueId) {
        deadlines.retain(|(waiter, _)| waiter != id);
    }
}

impl Waiter for TrackedWaiter {
    fn wait_until(&self, deadline: Option<Duration>) -> Timeout {
        let mut deadlines = lock_ignoring_poison(&self.deadlines);
        let timeout = self.waiter.wait_until(deadline);
        Self::forget_deadline(&mut deadlines, &self.id);
        if let (Some(deadline), Timeout::Unbounded) = (deadline, timeout) {
            deadlines.push((self.id.clone(), deadline));
        }
        timeout
    }
}

impl Drop for TrackedWaiter {
    fn drop(&mut self) {
        Self::forget_deadline(&mut lock_ignoring_poison(&self.deadlines), &self.id);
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

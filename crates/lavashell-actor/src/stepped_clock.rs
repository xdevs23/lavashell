// SPDX-License-Identifier: GPL-3.0-only
use crate::{Clock, Timeout, Waiter, lock_ignoring_poison};
use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct SteppedClock(Arc<Mutex<Steps>>);

#[derive(Default)]
struct Steps {
    now: Duration,
    deadlines: BTreeMap<u64, Deadline>,
    next_waiter: u64,
}

struct Deadline {
    time: Duration,
    wake: Arc<dyn Fn() + Send + Sync>,
}

struct SteppedWaiter {
    steps: Arc<Mutex<Steps>>,
    id: u64,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl SteppedClock {
    #[must_use]
    pub fn starting_at(now: Duration) -> Self {
        Self(Arc::new(Mutex::new(Steps {
            now,
            ..Steps::default()
        })))
    }

    pub fn advance_to(&self, time: Duration) {
        let mut steps = lock_ignoring_poison(&self.0);
        steps.now = steps.now.max(time);
        let now = steps.now;
        let (due, ahead): (BTreeMap<_, _>, _) = (mem::take(&mut steps.deadlines).into_iter())
            .partition(|(_, deadline)| deadline.time <= now);
        steps.deadlines = ahead;
        drop(steps);
        for deadline in due.into_values() {
            (deadline.wake)();
        }
    }

    #[must_use]
    pub fn next_deadline(&self) -> Option<Duration> {
        let steps = lock_ignoring_poison(&self.0);
        steps.deadlines.values().map(|deadline| deadline.time).min()
    }
}

impl Clock for SteppedClock {
    fn now(&self) -> Duration {
        lock_ignoring_poison(&self.0).now
    }

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter> {
        let mut steps = lock_ignoring_poison(&self.0);
        let id = steps.next_waiter;
        steps.next_waiter += 1;
        Box::new(SteppedWaiter {
            steps: Arc::clone(&self.0),
            id,
            wake,
        })
    }
}

impl Waiter for SteppedWaiter {
    fn wait_until(&self, deadline: Option<Duration>) -> Timeout {
        let mut steps = lock_ignoring_poison(&self.steps);
        let ahead = deadline.filter(|&time| time > steps.now);
        let _earlier_deadline_is_not_needed = match ahead {
            Some(time) => {
                let wake = Arc::clone(&self.wake);
                steps.deadlines.insert(self.id, Deadline { time, wake })
            }
            None => steps.deadlines.remove(&self.id),
        };
        if ahead == deadline {
            Timeout::Unbounded
        } else {
            Timeout::Passed
        }
    }
}

impl Drop for SteppedWaiter {
    fn drop(&mut self) {
        let _removed_deadline_is_not_needed =
            lock_ignoring_poison(&self.steps).deadlines.remove(&self.id);
    }
}

#[cfg(test)]
mod tests;

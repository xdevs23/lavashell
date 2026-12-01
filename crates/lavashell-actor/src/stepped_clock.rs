// SPDX-License-Identifier: GPL-3.0-only
use crate::{Clock, Timeout, Waiter, lock_ignoring_poison};
use lavashell_ids::UniqueId;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct SteppedClock(Arc<Mutex<Steps>>);

#[derive(Default)]
struct Steps {
    now: Duration,
    waiters_by_creation: Vec<RegisteredWaiter>,
}

struct RegisteredWaiter {
    id: UniqueId,
    deadline: Option<Deadline>,
}

struct Deadline {
    time: Duration,
    wake: Arc<dyn Fn() + Send + Sync>,
}

struct SteppedWaiter {
    steps: Arc<Mutex<Steps>>,
    id: UniqueId,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Steps {
    fn deadline_of(&mut self, waiter: &UniqueId) -> Option<&mut Option<Deadline>> {
        (self.waiters_by_creation.iter_mut())
            .find(|registered| registered.id == *waiter)
            .map(|registered| &mut registered.deadline)
    }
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
        let due: Vec<Deadline> = (steps.waiters_by_creation.iter_mut())
            .filter_map(|registered| (registered.deadline).take_if(|deadline| deadline.time <= now))
            .collect();
        drop(steps);
        for deadline in due {
            (deadline.wake)();
        }
    }

    #[must_use]
    pub fn next_deadline(&self) -> Option<Duration> {
        let steps = lock_ignoring_poison(&self.0);
        (steps.waiters_by_creation.iter())
            .filter_map(|registered| registered.deadline.as_ref())
            .map(|deadline| deadline.time)
            .min()
    }
}

impl Clock for SteppedClock {
    fn now(&self) -> Duration {
        lock_ignoring_poison(&self.0).now
    }

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter> {
        let id = UniqueId::new();
        lock_ignoring_poison(&self.0)
            .waiters_by_creation
            .push(RegisteredWaiter {
                id: id.clone(),
                deadline: None,
            });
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
        if let Some(waiting) = steps.deadline_of(&self.id) {
            *waiting = ahead.map(|time| Deadline {
                time,
                wake: Arc::clone(&self.wake),
            });
        }
        if ahead == deadline {
            Timeout::Unbounded
        } else {
            Timeout::Passed
        }
    }
}

impl Drop for SteppedWaiter {
    fn drop(&mut self) {
        (lock_ignoring_poison(&self.steps).waiters_by_creation)
            .retain(|registered| registered.id != self.id);
    }
}

#[cfg(test)]
mod tests;

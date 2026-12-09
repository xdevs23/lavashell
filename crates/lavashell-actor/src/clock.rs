// SPDX-License-Identifier: GPL-3.0-only
use crate::mailbox::mailbox_followed_by;
use crate::{Merge, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

pub trait Clock: Send + Sync {
    fn now(&self) -> Duration;

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter>;

    fn activity(&self) -> Option<Box<dyn Activity>> {
        None
    }
}

pub trait Waiter: Send {
    fn wait_until(&self, deadline: Option<Duration>) -> Timeout;
}

pub trait Activity: Send {
    fn work(&mut self);
    fn rest(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timeout {
    Passed,
    After(Duration),
    Unbounded,
}

#[must_use]
pub fn mailbox_on<T: Merge>(clock: &dyn Clock) -> (Sender<T>, Receiver<T>) {
    mailbox_followed_by(clock.activity())
}

impl Timeout {
    #[must_use]
    pub fn until(deadline: Option<Duration>, now: Duration) -> Self {
        let Some(deadline) = deadline else {
            return Self::Unbounded;
        };
        match deadline.checked_sub(now).filter(|left| !left.is_zero()) {
            Some(left) => Self::After(left),
            None => Self::Passed,
        }
    }
}

#[cfg(test)]
mod tests;

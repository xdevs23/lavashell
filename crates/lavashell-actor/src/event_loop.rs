// SPDX-License-Identifier: GPL-3.0-only
use crate::{Flow, Timeout};
use std::sync::Arc;

pub trait EventLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync>;
}

pub trait TimedEventLoop: EventLoop {
    fn add_timed_turns(
        &self,
        take_turn: Box<dyn FnMut() -> TimedFlow>,
    ) -> Arc<dyn Fn() + Send + Sync>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimedFlow {
    Wait(Timeout),
    Stop,
}

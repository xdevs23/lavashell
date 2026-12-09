// SPDX-License-Identifier: GPL-3.0-only
use crate::Flow;
use std::sync::Arc;

pub trait EventLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync>;
}

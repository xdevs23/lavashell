// SPDX-License-Identifier: GPL-3.0-only
use crate::turn_table::TurnTable;
use crate::{EventLoop, Flow};
use std::iter;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct SteppedLoop(TurnTable);

impl SteppedLoop {
    pub(crate) fn take_turn(&self) -> Option<Flow> {
        self.0.take_woken_turn()
    }

    pub(crate) fn run_until_idle(&self) -> usize {
        iter::from_fn(|| self.take_turn()).count()
    }
}

impl EventLoop for SteppedLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync> {
        self.0.add(take_turn)
    }
}

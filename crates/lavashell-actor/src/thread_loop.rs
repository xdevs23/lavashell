// SPDX-License-Identifier: GPL-3.0-only
use crate::turn_table::TurnTable;
use crate::{EventLoop, Flow};
use std::cell::Cell;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct ThreadLoop(TurnTable);

impl ThreadLoop {
    pub(crate) fn run_until<R>(&self, ended: &Cell<Option<R>>) -> R {
        loop {
            if let Some(end) = ended.take() {
                return end;
            }
            self.0.wait_for_turn();
        }
    }
}

impl EventLoop for ThreadLoop {
    fn add_turns(&self, take_turn: Box<dyn FnMut() -> Flow>) -> Arc<dyn Fn() + Send + Sync> {
        self.0.add(take_turn)
    }
}

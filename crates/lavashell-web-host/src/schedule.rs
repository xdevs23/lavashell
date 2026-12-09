// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{TimedFlow, Timeout};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrainPlan {
    QueueMicrotask,
    AlreadyQueued,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRest {
    Wait,
    ArmTimeout(i32),
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    Active,
    Ended,
}

#[derive(Debug, Default)]
pub struct TurnQueue {
    slots: Vec<SlotState>,
    woken: VecDeque<usize>,
    drain_queued: bool,
}

impl TurnQueue {
    #[must_use]
    pub fn add(&mut self) -> usize {
        let position = self.slots.len();
        self.slots.push(SlotState::Active);
        position
    }

    pub fn wake(&mut self, position: usize) -> DrainPlan {
        if self.slots.get(position) != Some(&SlotState::Active) {
            return DrainPlan::AlreadyQueued;
        }
        self.woken.push_back(position);
        if self.drain_queued {
            DrainPlan::AlreadyQueued
        } else {
            self.drain_queued = true;
            DrainPlan::QueueMicrotask
        }
    }

    pub fn next_woken(&mut self) -> Option<usize> {
        while let Some(position) = self.woken.pop_front() {
            if self.slots.get(position) == Some(&SlotState::Active) {
                return Some(position);
            }
        }
        self.drain_queued = false;
        None
    }

    pub fn rest(&mut self, position: usize, flow: TimedFlow) -> TurnRest {
        let Some(state) = self.slots.get_mut(position) else {
            return TurnRest::Stop;
        };
        if *state == SlotState::Ended {
            return TurnRest::Stop;
        }
        match flow {
            TimedFlow::Stop => {
                *state = SlotState::Ended;
                TurnRest::Stop
            }
            TimedFlow::Wait(Timeout::Unbounded) => TurnRest::Wait,
            TimedFlow::Wait(Timeout::Passed) => TurnRest::ArmTimeout(0),
            TimedFlow::Wait(Timeout::After(left)) => {
                TurnRest::ArmTimeout(timeout_milliseconds(left))
            }
        }
    }
}

// https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#timers
#[must_use]
pub fn timeout_milliseconds(after: Duration) -> i32 {
    let millisecond = Duration::from_millis(1).as_nanos();
    i32::try_from(after.as_nanos().div_ceil(millisecond)).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests;

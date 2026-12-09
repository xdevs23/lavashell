// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn sub_millisecond_waits_round_up_and_huge_waits_saturate() {
    assert_eq!(timeout_milliseconds(Duration::ZERO), 0);
    assert_eq!(timeout_milliseconds(Duration::from_nanos(1)), 1);
    assert_eq!(timeout_milliseconds(Duration::from_millis(1)), 1);
    assert_eq!(timeout_milliseconds(Duration::from_micros(1_001)), 2);
    assert_eq!(timeout_milliseconds(Duration::MAX), i32::MAX);
}

#[test]
fn multiple_wakes_queue_one_microtask_until_the_drain_empties() {
    let mut queue = TurnQueue::default();
    let first = queue.add();
    let second = queue.add();

    assert_eq!(queue.wake(first), DrainPlan::QueueMicrotask);
    assert_eq!(queue.wake(second), DrainPlan::AlreadyQueued);
    assert_eq!(queue.next_woken(), Some(first));
    assert_eq!(queue.wake(first), DrainPlan::AlreadyQueued);
    assert_eq!(queue.next_woken(), Some(second));
    assert_eq!(queue.next_woken(), Some(first));
    assert_eq!(queue.next_woken(), None);

    assert_eq!(queue.wake(second), DrainPlan::QueueMicrotask);
}

#[test]
fn passed_timeouts_yield_through_a_zero_millisecond_timer_and_stopped_turns_ignore_wakes() {
    let mut queue = TurnQueue::default();
    let slot = queue.add();

    assert_eq!(
        queue.rest(slot, TimedFlow::Wait(Timeout::Passed)),
        TurnRest::ArmTimeout(0)
    );
    assert_eq!(
        queue.rest(
            slot,
            TimedFlow::Wait(Timeout::After(Duration::from_micros(500)))
        ),
        TurnRest::ArmTimeout(1)
    );
    assert_eq!(
        queue.rest(slot, TimedFlow::Wait(Timeout::Unbounded)),
        TurnRest::Wait
    );

    assert_eq!(queue.wake(slot), DrainPlan::QueueMicrotask);
    assert_eq!(queue.rest(slot, TimedFlow::Stop), TurnRest::Stop);
    assert_eq!(queue.next_woken(), None);
    assert_eq!(queue.wake(slot), DrainPlan::AlreadyQueued);
}

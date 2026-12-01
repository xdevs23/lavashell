// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::MergeEffect;
use crate::test_items::{Item, Sum, set, step};
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

type TestResult = Result<(), Closed>;

#[test]
fn an_overwrite_merges_until_an_item_that_does_not_overwrite_fences_every_key() -> TestResult {
    let (sender, receiver) = mailbox();
    let pushed = [
        set(0, 1.0),
        set(1, 1.0),
        set(0, 2.0),
        step(1.0),
        set(0, 3.0),
        set(1, 2.0),
        set(0, 4.0),
        Item::Fence(1),
        set(0, 5.0),
    ];
    for item in pushed {
        sender.push(item)?;
    }
    let merged = [
        set(1, 1.0),
        set(0, 2.0),
        step(1.0),
        set(1, 2.0),
        set(0, 4.0),
        Item::Fence(1),
        set(0, 5.0),
    ];
    assert_eq!(receiver.take()?, merged);
    Ok(())
}

#[test]
fn an_overwrite_that_fences_merges_by_its_own_key_and_fences_the_other_key() -> TestResult {
    let (sender, receiver) = mailbox();
    let fencing = |value| Item::SetFencing {
        key: 1,
        fenced: 0,
        value,
    };
    for item in [set(0, 1.0), fencing(1.0), fencing(2.0), set(0, 2.0)] {
        sender.push(item)?;
    }
    assert_eq!(receiver.take()?, [set(0, 1.0), fencing(2.0), set(0, 2.0)]);
    Ok(())
}

#[test]
fn an_overwrite_replaces_the_waiting_item_of_its_key_behind_the_items_sent_before_it() -> TestResult
{
    let (sender, receiver) = mailbox();
    let pushed = [
        set(0, 1.0),
        set(1, 1.0),
        set(2, 1.0),
        set(0, 2.0),
        set(1, 2.0),
    ];
    for item in pushed {
        sender.push(item)?;
    }
    assert_eq!(receiver.take()?, [set(2, 1.0), set(0, 2.0), set(1, 2.0)]);
    Ok(())
}

#[test]
fn a_step_between_two_overwrites_of_a_key_keeps_the_earlier_one_before_it() -> TestResult {
    let (sender, receiver) = mailbox();
    let pushed = [set(0, 1.0), step(1.0), set(0, 2.0)];
    for item in pushed {
        sender.push(item)?;
    }
    assert_eq!(receiver.take()?, pushed);
    Ok(())
}

#[test]
fn an_item_with_its_own_absorb_folds_into_the_waiting_item_of_its_key() -> TestResult {
    let (sender, receiver) = mailbox();
    let amounts = [1.0, 2.0, 4.0];
    for amount in amounts {
        sender.push(Sum { key: 0, amount })?;
    }
    let amount = amounts.iter().sum();
    assert_eq!(receiver.take()?, [Sum { key: 0, amount }]);
    Ok(())
}

#[test]
fn an_item_with_its_own_absorb_folds_behind_an_item_of_another_key_sent_before_it() -> TestResult {
    let (sender, receiver) = mailbox();
    for (key, amount) in [(0, 1.0), (1, 1.0), (0, 2.0)] {
        sender.push(Sum { key, amount })?;
    }
    let folded = [
        Sum {
            key: 1,
            amount: 1.0,
        },
        Sum {
            key: 0,
            amount: 3.0,
        },
    ];
    assert_eq!(receiver.take()?, folded);
    Ok(())
}

#[test]
fn while_the_intake_is_closed_only_overwrites_pass_until_it_opens() -> TestResult {
    let (sender, receiver) = mailbox();
    let intake = receiver.intake();
    intake.close();
    let waiting = sender.clone();
    let pusher = thread::spawn(move || waiting.push(step(1.0)));
    sender.push(set(0, 1.0))?;
    assert_eq!(receiver.take()?, [set(0, 1.0)]);
    intake.open();
    assert_eq!(receiver.take()?, [step(1.0)]);
    assert!(matches!(pusher.join(), Ok(Ok(()))));
    Ok(())
}

#[test]
fn an_overwrite_passes_the_closed_intake_behind_the_items_sent_before_it() -> TestResult {
    let (sender, receiver) = mailbox();
    sender.push(set(0, 1.0))?;
    sender.push(set(1, 1.0))?;
    receiver.intake().close();
    sender.push(set(0, 2.0))?;
    assert_eq!(receiver.take()?, [set(1, 1.0), set(0, 2.0)]);
    Ok(())
}

#[test]
fn a_push_that_waits_fails_once_the_receiver_is_gone() {
    let (sender, receiver) = mailbox();
    receiver.intake().close();
    let pusher = thread::spawn(move || sender.push(step(1.0)));
    drop(receiver);
    assert!(matches!(pusher.join(), Ok(Err(Closed))));
}

struct Counted(Arc<AtomicUsize>);

impl Merge for Counted {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let _count_before_the_drop_is_not_needed = self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn items_left_waiting_when_the_receiver_is_gone_are_dropped_while_a_sender_remains() -> TestResult {
    let (sender, receiver) = mailbox();
    let drops = Arc::new(AtomicUsize::new(0));
    sender.push(Counted(Arc::clone(&drops)))?;
    sender.push(Counted(Arc::clone(&drops)))?;
    drop(receiver);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    assert!(matches!(
        sender.push(Counted(Arc::clone(&drops))),
        Err(Closed)
    ));
    Ok(())
}

#[test]
fn take_fails_once_every_sender_is_gone_and_no_item_waits() -> TestResult {
    let (sender, receiver) = mailbox();
    sender.push(step(1.0))?;
    drop(sender);
    assert_eq!(receiver.take()?, [step(1.0)]);
    assert_eq!(receiver.take(), Err(Closed));
    Ok(())
}

#[test]
fn take_arrived_returns_the_waiting_items_without_waiting_for_one() -> TestResult {
    let (sender, receiver) = mailbox();
    assert_eq!(receiver.take_arrived()?, []);
    sender.push(step(1.0))?;
    assert_eq!(receiver.take_arrived()?, [step(1.0)]);
    drop(sender);
    assert_eq!(receiver.take_arrived(), Err(Closed));
    Ok(())
}

#[test]
fn the_arrival_function_runs_when_set_for_an_item_in_the_empty_mailbox_and_once_senders_are_gone()
-> TestResult {
    let (sender, receiver) = mailbox();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    receiver.on_arrival(move || {
        let _count_before_the_wake_is_not_needed = counted.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    sender.push(step(1.0))?;
    sender.push(step(2.0))?;
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert_eq!(receiver.take()?, [step(1.0), step(2.0)]);
    sender.push(step(3.0))?;
    drop(sender);
    assert_eq!(wakes.load(Ordering::SeqCst), 4);
    Ok(())
}

#[test]
fn a_mailbox_poisoned_by_a_panicking_thread_is_closed_for_both_ends() {
    let (sender, receiver) = mailbox();
    let poisoner = thread::scope(|scope| {
        scope
            .spawn(|| {
                let _mailbox_locked_while_the_thread_panics = receiver.shared.lock();
                resume_unwind(Box::new("the mailbox is held while the thread panics"));
            })
            .join()
    });
    assert!(poisoner.is_err());
    assert_eq!(sender.push(step(1.0)), Err(Closed));
    assert_eq!(receiver.take_arrived(), Err(Closed));
    assert_eq!(receiver.take(), Err(Closed));
}

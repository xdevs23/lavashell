// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_items::{Item, set, step};
use crate::test_loop::SteppedLoop;
use crate::{Merge, MergeEffect, Offered, Sender, mailbox};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

type TestResult = Result<(), Closed>;

#[derive(Debug, PartialEq, thiserror::Error)]
#[error("the test actor failed")]
struct Failed;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Note(u8),
    Latest(u8),
    Fail,
    Panic,
    Stop,
}

impl Merge for Input {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        match self {
            Self::Latest(_) => MergeEffect::Overwrites(()),
            Self::Note(_) | Self::Fail | Self::Panic | Self::Stop => MergeEffect::Appends,
        }
    }
}

#[derive(Default)]
struct Observed {
    handled: Rc<RefCell<Vec<Input>>>,
    dropped: Rc<Cell<bool>>,
    ended: Rc<RefCell<Option<Result<(), Failed>>>>,
}

struct Recorder {
    handled: Rc<RefCell<Vec<Input>>>,
    dropped: Rc<Cell<bool>>,
}

impl Actor for Recorder {
    type Input = Input;
    type Error = Failed;

    fn handle(&mut self, input: Input) -> Result<Flow, Failed> {
        match input {
            Input::Note(_) | Input::Latest(_) => {
                self.handled.borrow_mut().push(input);
                Ok(Flow::Continue)
            }
            Input::Fail => Err(Failed),
            Input::Panic => resume_unwind(Box::new("the test actor panics while it handles")),
            Input::Stop => Ok(Flow::Stop),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

fn deliver<T: Merge>(sender: &Sender<T>, item: T) -> TestResult {
    assert_eq!(sender.offer(item)?, Offered::Arrived);
    Ok(())
}

fn spawn_recorder(event_loop: &SteppedLoop, inbox: Receiver<Input>) -> Observed {
    let observed = Observed::default();
    let recorder = Recorder {
        handled: Rc::clone(&observed.handled),
        dropped: Rc::clone(&observed.dropped),
    };
    let ended = Rc::clone(&observed.ended);
    spawn_on(event_loop, inbox, recorder, move |end| {
        *ended.borrow_mut() = Some(end);
    });
    observed
}

#[test]
fn an_actor_handles_nothing_before_its_turn_and_every_arrived_input_in_order_on_it() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    for note in 1..=3 {
        deliver(&sender, Input::Note(note))?;
    }
    assert!(observed.handled.borrow().is_empty());
    assert_eq!(event_loop.take_turn(), Some(Flow::Continue));
    let notes = [Input::Note(1), Input::Note(2), Input::Note(3)];
    assert_eq!(*observed.handled.borrow(), notes);
    assert_eq!(event_loop.run_until_idle(), 1);
    assert_eq!(*observed.handled.borrow(), notes);
    assert!(observed.ended.borrow().is_none());
    Ok(())
}

#[test]
fn inputs_that_arrive_between_two_turns_merge_into_one_batch() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    assert_eq!(event_loop.run_until_idle(), 1);
    for input in [Input::Latest(1), Input::Latest(2), Input::Note(3)] {
        deliver(&sender, input)?;
    }
    assert_eq!(event_loop.run_until_idle(), 1);
    assert_eq!(
        *observed.handled.borrow(),
        [Input::Latest(2), Input::Note(3)]
    );
    Ok(())
}

#[test]
fn an_actor_ends_cleanly_once_every_sender_is_gone_and_its_inputs_are_handled() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    deliver(&sender, Input::Note(1))?;
    drop(sender);
    assert!(!observed.dropped.get());
    assert_eq!(event_loop.run_until_idle(), 1);
    assert_eq!(*observed.handled.borrow(), [Input::Note(1)]);
    assert_eq!(*observed.ended.borrow(), Some(Ok(())));
    assert!(observed.dropped.get());
    Ok(())
}

#[test]
fn an_actor_that_stops_drops_the_inputs_after_the_stop_and_closes_its_inbox() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    for input in [Input::Note(1), Input::Stop, Input::Note(2)] {
        deliver(&sender, input)?;
    }
    assert_eq!(event_loop.run_until_idle(), 1);
    assert_eq!(*observed.handled.borrow(), [Input::Note(1)]);
    assert_eq!(*observed.ended.borrow(), Some(Ok(())));
    assert!(observed.dropped.get());
    assert_eq!(sender.offer(Input::Note(3)), Err(Closed));
    assert_eq!(event_loop.run_until_idle(), 0);
    Ok(())
}

#[test]
fn an_actor_that_fails_ends_with_its_failure_and_closes_its_inbox() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    deliver(&sender, Input::Fail)?;
    assert_eq!(event_loop.run_until_idle(), 1);
    assert_eq!(*observed.ended.borrow(), Some(Err(Failed)));
    assert!(observed.dropped.get());
    assert_eq!(sender.offer(Input::Note(1)), Err(Closed));
    Ok(())
}

#[test]
fn a_panic_in_a_turn_reaches_the_loop_and_drops_the_actor_without_an_end() -> TestResult {
    let event_loop = SteppedLoop::default();
    let (sender, inbox) = mailbox();
    let observed = spawn_recorder(&event_loop, inbox);
    deliver(&sender, Input::Panic)?;
    let turns = catch_unwind(AssertUnwindSafe(|| event_loop.run_until_idle()));
    assert!(turns.is_err());
    assert!(observed.dropped.get());
    assert!(observed.ended.borrow().is_none());
    assert_eq!(sender.offer(Input::Note(1)), Err(Closed));
    assert_eq!(event_loop.run_until_idle(), 0);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    First,
    Second,
}

struct Ball(u8);

impl Merge for Ball {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

struct Player {
    side: Side,
    partner: Sender<Ball>,
    last_hit: u8,
    hits: Rc<RefCell<Vec<(Side, u8)>>>,
}

impl Actor for Player {
    type Input = Ball;
    type Error = Closed;

    fn handle(&mut self, Ball(hit): Ball) -> Result<Flow, Closed> {
        self.hits.borrow_mut().push((self.side, hit));
        if hit == self.last_hit {
            return Ok(Flow::Stop);
        }
        assert_eq!(self.partner.offer(Ball(hit + 1))?, Offered::Arrived);
        Ok(Flow::Continue)
    }
}

#[test]
fn two_actors_on_one_loop_send_to_each_other_until_one_stops_and_the_other_runs_out_of_senders()
-> TestResult {
    let event_loop = SteppedLoop::default();
    let (to_first, first_inbox) = mailbox();
    let (to_second, second_inbox) = mailbox();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let players = [
        (Side::First, first_inbox, to_second.clone()),
        (Side::Second, second_inbox, to_first.clone()),
    ];
    for (side, inbox, partner) in players {
        let player = Player {
            side,
            partner,
            last_hit: 5,
            hits: Rc::clone(&hits),
        };
        let ends = Rc::clone(&ends);
        spawn_on(&event_loop, inbox, player, move |end| {
            ends.borrow_mut().push(end);
        });
    }
    deliver(&to_first, Ball(0))?;
    drop((to_first, to_second));
    assert_eq!(event_loop.run_until_idle(), 7);
    let expected: Vec<(Side, u8)> = (0..=5)
        .map(|hit| match hit % 2 {
            0 => (Side::First, hit),
            _ => (Side::Second, hit),
        })
        .collect();
    assert_eq!(*hits.borrow(), expected);
    assert_eq!(*ends.borrow(), [Ok(()), Ok(())]);
    Ok(())
}

struct Forwarder {
    target: Sender<Item>,
    offers: Rc<RefCell<Vec<Offered>>>,
}

impl Actor for Forwarder {
    type Input = Item;
    type Error = Closed;

    fn handle(&mut self, item: Item) -> Result<Flow, Closed> {
        let offered = self.target.offer(item)?;
        self.offers.borrow_mut().push(offered);
        Ok(Flow::Continue)
    }
}

struct Collector(Rc<RefCell<Vec<Item>>>);

impl Actor for Collector {
    type Input = Item;
    type Error = Closed;

    fn handle(&mut self, item: Item) -> Result<Flow, Closed> {
        self.0.borrow_mut().push(item);
        Ok(Flow::Continue)
    }
}

#[test]
fn an_actor_offering_into_a_closed_intake_finishes_its_turn_and_the_held_items_arrive_once_it_opens()
-> TestResult {
    let event_loop = SteppedLoop::default();
    let (to_forwarder, forwarder_inbox) = mailbox();
    let (to_collector, collector_inbox) = mailbox();
    let intake = collector_inbox.intake();
    intake.close();
    let offers = Rc::new(RefCell::new(Vec::new()));
    let forwarder = Forwarder {
        target: to_collector.clone(),
        offers: Rc::clone(&offers),
    };
    let collected = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let record_end = |ends: &Rc<RefCell<Vec<_>>>| {
        let ends = Rc::clone(ends);
        move |end| ends.borrow_mut().push(end)
    };
    spawn_on(&event_loop, forwarder_inbox, forwarder, record_end(&ends));
    let collector = Collector(Rc::clone(&collected));
    spawn_on(&event_loop, collector_inbox, collector, record_end(&ends));
    for item in [step(1.0), set(0, 1.0), step(2.0)] {
        deliver(&to_forwarder, item)?;
    }
    deliver(&to_collector, set(1, 1.0))?;
    assert_eq!(event_loop.run_until_idle(), 4);
    assert_eq!(*offers.borrow(), [Offered::Held; 3]);
    assert_eq!(*collected.borrow(), [set(1, 1.0)]);
    intake.open();
    assert_eq!(event_loop.run_until_idle(), 1);
    let arrived = [set(1, 1.0), step(1.0), set(0, 1.0), step(2.0)];
    assert_eq!(*collected.borrow(), arrived);
    assert!(ends.borrow().is_empty());
    drop((to_forwarder, to_collector));
    assert_eq!(event_loop.run_until_idle(), 2);
    assert_eq!(*ends.borrow(), [Ok(()), Ok(())]);
    Ok(())
}

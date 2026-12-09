// SPDX-License-Identifier: GPL-3.0-only
use crate::{Actor, Closed, EventLoop, Flow, Receiver};
use std::mem;
use std::ops::ControlFlow;
use std::rc::Rc;

pub fn spawn_on<A: Actor + 'static>(
    event_loop: &dyn EventLoop,
    inbox: Receiver<A::Input>,
    actor: A,
    ended: impl FnOnce(Result<(), A::Error>) + 'static,
) {
    let inbox = Rc::new(inbox);
    let mut turns = ActorTurns::Running {
        actor,
        inbox: Rc::clone(&inbox),
        ended,
    };
    let wake = event_loop.add_turns(Box::new(move || turns.take_turn()));
    inbox.on_arrival(move || wake());
}

enum ActorTurns<A: Actor, E> {
    Running {
        actor: A,
        inbox: Rc<Receiver<A::Input>>,
        ended: E,
    },
    Ended,
}

impl<A: Actor, E: FnOnce(Result<(), A::Error>)> ActorTurns<A, E> {
    fn take_turn(&mut self) -> Flow {
        let Self::Running { actor, inbox, .. } = self else {
            return Flow::Stop;
        };
        let ControlFlow::Break(end) = deliver_arrived(actor, inbox) else {
            return Flow::Continue;
        };
        if let Self::Running {
            actor,
            inbox,
            ended,
        } = mem::replace(self, Self::Ended)
        {
            drop((actor, inbox));
            ended(end);
        }
        Flow::Stop
    }
}

fn deliver_arrived<A: Actor>(
    actor: &mut A,
    inbox: &Receiver<A::Input>,
) -> ControlFlow<Result<(), A::Error>> {
    loop {
        inbox.rest_if_empty();
        let inputs = match inbox.take_arrived() {
            Ok(inputs) if inputs.is_empty() => return ControlFlow::Continue(()),
            Ok(inputs) => inputs,
            Err(Closed) => return ControlFlow::Break(Ok(())),
        };
        for input in inputs {
            match actor.handle(input) {
                Ok(Flow::Continue) => {}
                Ok(Flow::Stop) => return ControlFlow::Break(Ok(())),
                Err(error) => return ControlFlow::Break(Err(error)),
            }
        }
    }
}

#[cfg(test)]
mod tests;

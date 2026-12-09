// SPDX-License-Identifier: GPL-3.0-only
use super::{StartedViews, connect_views, run_outcome};
use crate::run::{RunError, RuntimeSetup};
use crate::start_failure::StartFailure;
use crate::stoppable_actor::{EndWake, StartedActors};
use crate::view_actor::{
    Next, StopInputs, StopNotice, Stopped, Stopping, ViewActor, ViewEnd, ViewError, ViewInput,
    ViewStop,
};
use lavashell_actor::{
    ActorHome, Clock, Closed, EventLoop, Flow, Receiver, TimedEventLoop, TimedFlow, Timeout, Waker,
};
use lavashell_platform::{EventLoopPlatform, RenderedPlatform};
use lavashell_renderer::SystemFonts;
use std::cell::RefCell;
use std::convert;
use std::mem;
use std::ops::ControlFlow;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub(crate) type RunEnded<P> = Box<dyn FnOnce(Result<(), RunError<P>>)>;

struct FinishedRun<P: RenderedPlatform> {
    ended: RunEnded<P>,
    outcome: Result<(), RunError<P>>,
}

pub(crate) fn drive<P: RenderedPlatform + EventLoopPlatform>(
    setup: RuntimeSetup,
    system_fonts: SystemFonts,
    platform_setup: P::Setup,
    event_loop: &Rc<dyn TimedEventLoop>,
    ended: RunEnded<P>,
) {
    let actors_loop: Rc<dyn EventLoop> = event_loop.clone();
    let home = ActorHome::EventLoop(actors_loop);
    let (views, inputs) = match connect_views::<P>(setup, platform_setup, convert::identity) {
        Ok(connected) => connected,
        Err(error) => return ended(Err(error)),
    };
    let clock = views.clock();
    let inputs = Rc::new(inputs);
    let StartedViews {
        platform,
        view,
        inbox,
        links,
    } = match views.start(system_fonts, &home) {
        Ok(started) => started,
        Err(failure) => return end_after_started_actors(failure, event_loop, &inputs, ended),
    };
    let completion = Rc::new(RefCell::new(RunCompletion {
        view: None,
        platform: None,
        ended: Some(ended),
    }));
    let notice = StopNotice::new(&inbox, Stopped::Platform);
    let platform_completion = Rc::clone(&completion);
    let served = Box::new(move |served: Result<(), P::Error>| {
        drop(notice);
        complete(&platform_completion, |run| {
            run.platform = Some(served.map_err(RunError::Platform));
        });
    });
    platform.serve_on(Rc::clone(event_loop), links, served);
    drop(inbox);
    let mut turns = ViewTurns {
        stage: ViewStage::Running(Box::new(view)),
        waker: Arc::new(inputs.waker()),
        inputs: Rc::clone(&inputs),
        clock,
        deadline: None,
        step_due: true,
        completion,
    };
    let wake = event_loop.add_timed_turns(Box::new(move || turns.take_turn()));
    inputs.on_arrival(move || wake());
}

fn end_after_started_actors<P: RenderedPlatform>(
    failure: StartFailure<P>,
    event_loop: &Rc<dyn TimedEventLoop>,
    inputs: &Rc<Receiver<ViewInput>>,
    ended: RunEnded<P>,
) {
    let StartFailure { error, mut started } = failure;
    if started.is_empty() {
        return ended(Err(error));
    }
    started.request_stops();
    let waker = inputs.waker();
    let wake: EndWake = Arc::new(move || waker.wake());
    started.wake_when_ended(&wake);
    let mut stopping = Some(StoppingStart {
        started,
        error,
        ended,
    });
    let actors_loop: &dyn EventLoop = event_loop.as_ref();
    let woken = Rc::clone(inputs);
    let wake = actors_loop.add_turns(Box::new(move || {
        let Some(stop) = &mut stopping else {
            return Flow::Stop;
        };
        if !stop.started.take_ends() {
            woken.rest_if_empty();
            return Flow::Continue;
        }
        if let Some(StoppingStart { error, ended, .. }) = stopping.take() {
            ended(Err(error));
        }
        Flow::Stop
    }));
    inputs.on_arrival(move || wake());
}

struct StoppingStart<P: RenderedPlatform> {
    started: StartedActors,
    error: RunError<P>,
    ended: RunEnded<P>,
}

struct RunCompletion<P: RenderedPlatform> {
    view: Option<ViewEnd<P>>,
    platform: Option<Result<(), RunError<P>>>,
    ended: Option<RunEnded<P>>,
}

impl<P: RenderedPlatform> RunCompletion<P> {
    fn take_finished(&mut self) -> Option<FinishedRun<P>> {
        if self.view.is_none() || self.platform.is_none() {
            return None;
        }
        let outcome = run_outcome(self.view.take()?, self.platform.take()?);
        let ended = self.ended.take()?;
        Some(FinishedRun { ended, outcome })
    }
}

fn complete<P: RenderedPlatform>(
    completion: &RefCell<RunCompletion<P>>,
    record: impl FnOnce(&mut RunCompletion<P>),
) {
    let finished = {
        let mut run = completion.borrow_mut();
        record(&mut run);
        run.take_finished()
    };
    if let Some(FinishedRun { ended, outcome }) = finished {
        ended(outcome);
    }
}

struct ViewTurns<P: RenderedPlatform> {
    stage: ViewStage<P>,
    waker: Arc<Waker<ViewInput>>,
    inputs: Rc<Receiver<ViewInput>>,
    clock: Arc<dyn Clock>,
    deadline: Option<Duration>,
    step_due: bool,
    completion: Rc<RefCell<RunCompletion<P>>>,
}

enum ViewStage<P: RenderedPlatform> {
    Running(Box<ViewActor<P>>),
    Stopping(ViewStop<P>),
    Ended,
}

impl<P: RenderedPlatform> ViewTurns<P> {
    fn take_turn(&mut self) -> TimedFlow {
        loop {
            match mem::replace(&mut self.stage, ViewStage::Ended) {
                ViewStage::Running(mut view) => match self.run(&mut view) {
                    ControlFlow::Continue(timeout) => {
                        self.stage = ViewStage::Running(view);
                        return TimedFlow::Wait(timeout);
                    }
                    ControlFlow::Break(ran) => self.begin_stop(view, ran),
                },
                ViewStage::Stopping(stop) => {
                    let (nothing_arrived, arrived) = match self.inputs.take_arrived() {
                        Ok(items) => (items.is_empty(), StopInputs::Arrived(items)),
                        Err(Closed) => (true, StopInputs::SendersGone),
                    };
                    self.enter(stop.receive(arrived));
                    if !matches!(self.stage, ViewStage::Stopping(_)) {
                        continue;
                    }
                    if !nothing_arrived {
                        return TimedFlow::Wait(Timeout::Passed);
                    }
                    self.inputs.rest_if_empty();
                    return TimedFlow::Wait(Timeout::Unbounded);
                }
                ViewStage::Ended => return TimedFlow::Stop,
            }
        }
    }

    fn run(&mut self, view: &mut ViewActor<P>) -> ControlFlow<Result<(), ViewError>, Timeout> {
        if mem::take(&mut self.step_due) {
            match view.step() {
                Ok(Next::WaitUntil(deadline)) => self.deadline = deadline,
                Ok(Next::Finished) => return ControlFlow::Break(Ok(())),
                Err(error) => return ControlFlow::Break(Err(error)),
            }
        }
        match self.inputs.take_arrived() {
            Err(Closed) => ControlFlow::Break(Err(ViewError::Stopped(Stopped::Platform))),
            Ok(items) if !items.is_empty() => {
                if let Err(error) = view.handle_batch(items) {
                    return ControlFlow::Break(Err(error));
                }
                self.step_due = true;
                ControlFlow::Continue(Timeout::Passed)
            }
            Ok(_) => match Timeout::until(self.deadline, self.clock.now()) {
                Timeout::Passed => {
                    self.step_due = true;
                    ControlFlow::Continue(Timeout::Passed)
                }
                waiting => {
                    self.inputs.rest_if_empty();
                    ControlFlow::Continue(waiting)
                }
            },
        }
    }

    fn begin_stop(&mut self, view: Box<ViewActor<P>>, ran: Result<(), ViewError>) {
        let waker = Arc::clone(&self.waker);
        self.enter(view.begin_stop(ran, move || waker.wake()));
    }

    fn enter(&mut self, stopping: Stopping<P>) {
        match stopping {
            Stopping::Waiting(stop) => self.stage = ViewStage::Stopping(stop),
            Stopping::Ended(end) => {
                self.stage = ViewStage::Ended;
                complete(&self.completion, |run| run.view = Some(end));
            }
        }
    }
}

#[cfg(test)]
mod tests;

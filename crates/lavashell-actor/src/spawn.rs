// SPDX-License-Identifier: GPL-3.0-only
use crate::thread_loop::ThreadLoop;
use crate::{Actor, JoinError, Merge, Receiver, SpawnError, spawn_on};
use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

pub fn spawn<A, F>(
    name: &str,
    inbox: Receiver<A::Input>,
    start: F,
) -> Result<Handle<A>, SpawnError<A::Error>>
where
    A: Actor + 'static,
    <A::Input as Merge>::Key: Send,
    F: FnOnce() -> Result<A, A::Error> + Send + 'static,
{
    let (reported, end) = mpsc::sync_channel(1);
    let (thread, ()) = spawn_reporting(
        name,
        inbox,
        move || start().map(|actor| (actor, ())),
        move |ended| {
            send_unless_abandoned(&reported, ended);
        },
    )?;
    Ok(Handle { thread, end })
}

pub(crate) fn spawn_reporting<A, T, F>(
    name: &str,
    inbox: Receiver<A::Input>,
    start: F,
    report: impl FnOnce(Result<(), JoinError<A::Error>>) + Send + 'static,
) -> Result<(JoinHandle<()>, T), SpawnError<A::Error>>
where
    A: Actor + 'static,
    T: Send + 'static,
    <A::Input as Merge>::Key: Send,
    F: FnOnce() -> Result<(A, T), A::Error> + Send + 'static,
{
    let (started, start_outcome) = mpsc::sync_channel(1);
    let thread = (thread::Builder::new().name(name.to_owned()))
        .spawn(move || {
            let (actor, output) = match start() {
                Ok(started_actor) => started_actor,
                Err(error) => return send_unless_abandoned(&started, Err(error)),
            };
            send_unless_abandoned(&started, Ok(output));
            let ran = panic::catch_unwind(AssertUnwindSafe(|| run_on_this_thread(inbox, actor)));
            report(match ran {
                Ok(stopped) => stopped.map_err(JoinError::Failed),
                Err(_) => Err(JoinError::Panicked),
            });
        })
        .map_err(SpawnError::Thread)?;
    match start_outcome.recv() {
        Ok(Ok(output)) => Ok((thread, output)),
        Ok(Err(error)) => Err(SpawnError::Start(error)),
        Err(mpsc::RecvError) => Err(SpawnError::Panicked),
    }
}

fn send_unless_abandoned<T>(receiving: &mpsc::SyncSender<T>, outcome: T) {
    if let Err(mpsc::SendError(unread)) = receiving.send(outcome) {
        drop(unread);
    }
}

fn run_on_this_thread<A: Actor + 'static>(
    inbox: Receiver<A::Input>,
    actor: A,
) -> Result<(), A::Error> {
    let thread_loop = ThreadLoop::default();
    let end = Rc::new(Cell::new(None));
    let reported = Rc::clone(&end);
    spawn_on(&thread_loop, inbox, actor, move |ended| {
        reported.set(Some(ended));
    });
    thread_loop.run_until(&end)
}

pub struct Handle<A: Actor> {
    thread: JoinHandle<()>,
    end: mpsc::Receiver<Result<(), JoinError<A::Error>>>,
}

impl<A: Actor> Handle<A> {
    pub fn join(self) -> Result<(), JoinError<A::Error>> {
        let ended = self.end.recv();
        match (self.thread.join(), ended) {
            (Ok(()), Ok(ended)) => ended,
            (Err(_), _) | (Ok(()), Err(mpsc::RecvError)) => Err(JoinError::Panicked),
        }
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use super::{Error, PipeTransfers, Pipes, Transfer};
use crate::watches::{self, AfterReady};
use lavashell_core::transfer::Cancellation;
use lavashell_platform::{PipeProgress, Readiness, WatchId, WatchSource};
use std::cell::RefCell;
use std::io;
use std::rc::{Rc, Weak};

impl<E: From<Error> + From<Cancellation> + 'static> PipeTransfers<E> {
    pub fn start(&self, transfer: Transfer<E>) -> Option<WatchId> {
        let watches = self.0.borrow().watches.clone();
        let weak_pipes = Rc::downgrade(&self.0);
        let started = (transfer.watch_source())
            .map_err(|source| E::from(Error::WatchPipe(source)))
            .and_then(|pipe| {
                let on_ready = move |watch| advance(&weak_pipes, watch);
                (watches.watch(pipe, transfer.readiness(), on_ready)).map_err(watch_failure)
            });
        match started {
            Ok(watch) => {
                if let Some(replaced) = self.0.borrow_mut().transfers.insert(watch, transfer) {
                    replaced.finish(Err(E::from(Error::WatchReused(watch))));
                }
                Some(watch)
            }
            Err(error) => {
                transfer.finish(Err(error));
                None
            }
        }
    }
}

impl<E> Transfer<E> {
    fn watch_source(&self) -> io::Result<WatchSource> {
        match self {
            Self::Receive { pipe, .. } => pipe.watch_source(),
            Self::Send { pipe, .. } => pipe.watch_source(),
        }
    }

    fn readiness(&self) -> Readiness {
        match self {
            Self::Receive { .. } => Readiness::Readable,
            Self::Send { .. } => Readiness::Writable,
        }
    }
}

fn watch_failure<E: From<Error> + From<Cancellation>>(error: watches::Error) -> E {
    match error {
        watches::Error::Cancelled(reason) => E::from(reason),
        exhausted @ watches::Error::NumberWatch(_) => E::from(Error::Watch(exhausted)),
    }
}

fn advance<E: From<Error>>(pipes: &Weak<RefCell<Pipes<E>>>, watch: WatchId) -> AfterReady {
    let Some(pipes) = pipes.upgrade() else {
        return AfterReady::End;
    };
    let mut current = pipes.borrow_mut();
    let Some(transfer) = current.transfers.get_mut(&watch) else {
        return AfterReady::End;
    };
    let result = match transfer.move_available() {
        Ok(PipeProgress::Pending) => return AfterReady::Keep,
        Ok(PipeProgress::Complete) => Ok(()),
        Err(error) => Err(E::from(error)),
    };
    let ended = current.transfers.remove(&watch);
    drop(current);
    if let Some(transfer) = ended {
        transfer.finish(result);
    }
    AfterReady::End
}

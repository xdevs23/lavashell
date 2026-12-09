// SPDX-License-Identifier: GPL-3.0-only
#[cfg(unix)]
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum SpawnError<E> {
    #[cfg(unix)]
    #[error("the thread for the actor could not be created")]
    Thread(#[source] io::Error),
    #[error("the actor could not start")]
    Start(#[source] E),
    #[cfg(unix)]
    #[error("the thread for the actor panicked before the actor started")]
    Panicked,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JoinError<E> {
    #[error("the actor failed")]
    Failed(#[source] E),
    #[cfg(unix)]
    #[error("the thread running the actor panicked")]
    Panicked,
}

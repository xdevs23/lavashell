// SPDX-License-Identifier: GPL-3.0-only
use rustix::io::Errno;

#[derive(Debug, thiserror::Error)]
pub enum DisplayFramesError {
    #[error("cannot create the event that stops the thread that requests display frames")]
    CreateStopEvent(#[source] Errno),
    #[error("cannot create the event that wakes the thread that requests display frames")]
    CreateRequestEvent(#[source] Errno),
    #[error("cannot start the thread that requests display frames")]
    StartThread(#[source] std::io::Error),
    #[error("the thread that requests display frames has no Choreographer")]
    NoChoreographer,
    #[error("the looper of the thread that requests display frames failed")]
    Poll,
    #[error("the thread that requests display frames cannot read the event that wakes it")]
    ReadRequestEvent(#[source] Errno),
}

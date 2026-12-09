// SPDX-License-Identifier: GPL-3.0-only
use lavashell_platform::PipeReadError;
use rustix::io::Errno;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum PipeError {
    #[error(
        "cannot create the event that announces pipe transfers to the thread moving their bytes"
    )]
    CreateArrivalEvent(#[source] Errno),
    #[error("cannot start the thread that moves the bytes of pipe transfers")]
    StartWorker(#[source] io::Error),
    #[error(
        "the thread that moves the bytes of pipe transfers cannot read the event announcing them"
    )]
    ReadArrivalEvent(#[source] Errno),
    #[error("cannot poll the pipes of transfers")]
    Poll(#[source] Errno),
    #[error("the thread that moves the bytes of pipe transfers panicked")]
    WorkerPanicked,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DrainError {
    #[error("cannot make the pipe to drain nonblocking")]
    Unblock(#[source] Errno),
    #[error("cannot read the pipe to drain")]
    Read(#[source] PipeReadError),
}

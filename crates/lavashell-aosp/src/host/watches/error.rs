// SPDX-License-Identifier: GPL-3.0-only
use rustix::io::Errno;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    #[error("cannot create the event that announces watch requests to the thread polling them")]
    CreateArrivalEvent(#[source] Errno),
    #[error("cannot start the thread that polls the watched descriptors")]
    StartPoller(#[source] io::Error),
    #[error(
        "the thread that polls the watched descriptors cannot read the event announcing requests"
    )]
    ReadArrivalEvent(#[source] Errno),
    #[error("cannot poll the watched descriptors")]
    Poll(#[source] Errno),
    #[error("the thread that polls the watched descriptors panicked")]
    PollerPanicked,
}

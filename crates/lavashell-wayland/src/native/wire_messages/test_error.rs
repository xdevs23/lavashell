// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use sctk::reexports::client::DispatchError;
use sctk::reexports::client::globals::BindError;
use std::array::TryFromSliceError;
use std::io;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireTestError {
    #[error("the socket could not be made non-blocking")]
    ConfigureSocket(#[source] io::Error),
    #[error("the requests of the client could not be read")]
    ReadProtocol(#[source] io::Error),
    #[error("a protocol word is shorter than four bytes")]
    ShortWord(#[from] TryFromSliceError),
    #[error("an event of the compositor could not be written")]
    WriteProtocol(#[source] io::Error),
    #[error("the socket of the client could not be duplicated")]
    DuplicateSocket(#[source] io::Error),
    #[error("requests could not be written into the socket of the client")]
    FillRequests(#[source] io::Error),
    #[error("a protocol message is longer than the protocol allows")]
    EventLength(#[source] TryFromIntError),
    #[error("a global advertised by the compositor could not be bound")]
    BindGlobal(#[from] BindError),
    #[error("the {0} was not created")]
    Missing(&'static str),
    #[error("the events of the compositor could not be dispatched")]
    Dispatch(#[from] DispatchError),
}

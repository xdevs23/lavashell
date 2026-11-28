// SPDX-License-Identifier: GPL-3.0-only
use crate::child_test::ChildTestError;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum TestBusError {
    #[error("the test fixture could not create the runtime directory for the private bus")]
    CreateRuntimeDirectory(#[source] io::Error),
    #[error("the test fixture could not write the configuration for the private bus")]
    WriteBusConfig(#[source] io::Error),
    #[error("the dbus-daemon could not start")]
    StartBusDaemon(#[source] io::Error),
    #[error("the address of the private bus could not be read")]
    ReadBusAddress(#[source] io::Error),
    #[error("the dbus-daemon printed no address")]
    NoBusAddress,
    #[error("the path to the test executable is unknown")]
    FindTestExecutable(#[source] io::Error),
    #[error(transparent)]
    ChildTest(#[from] ChildTestError),
}

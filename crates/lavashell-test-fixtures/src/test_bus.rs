// SPDX-License-Identifier: GPL-3.0-only
use crate::child_test;
use std::path::PathBuf;

mod error;
mod private_bus;

pub use error::TestBusError;
use private_bus::PrivateBus;

pub fn current_test_executable() -> Result<PathBuf, TestBusError> {
    std::env::current_exe().map_err(TestBusError::FindTestExecutable)
}

pub fn run<E: From<TestBusError>>(
    address_variables: &[&str],
    child: fn() -> Result<(), E>,
) -> Result<(), E> {
    if child_test::running_as_child() {
        return child();
    }
    let bus = PrivateBus::start(&[])?;
    child_test::run_in_child(|command| {
        let _configured_command = command.envs(
            address_variables
                .iter()
                .map(|variable| (variable, bus.address())),
        );
    })
    .map_err(TestBusError::from)?;
    Ok(())
}

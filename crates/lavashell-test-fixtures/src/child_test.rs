// SPDX-License-Identifier: GPL-3.0-only
use std::io;
use std::process::{Command, ExitStatus, Stdio};

const CHILD_MARKER: &str = "LAVASHELL_CHILD_TEST";

#[derive(Debug, thiserror::Error)]
pub enum ChildTestError {
    #[error("the path to the test executable is unknown")]
    FindTestExecutable(#[source] io::Error),
    #[error("the child test could not run")]
    RunChildTest(#[source] io::Error),
    #[error("the thread of the test has no name to run the child test by")]
    UnnamedTestThread,
    #[error("the child test ended with {0}")]
    ChildTestFailed(ExitStatus),
    #[error("the child run of {0} did not report exactly one passed test")]
    ChildTestNotRunOnce(String),
}

#[must_use]
pub fn running_as_child() -> bool {
    std::env::var_os(CHILD_MARKER).is_some()
}

pub fn run_in_child(set_up: impl FnOnce(&mut Command)) -> Result<(), ChildTestError> {
    let test = std::thread::current()
        .name()
        .ok_or(ChildTestError::UnnamedTestThread)?
        .to_owned();
    let executable = std::env::current_exe().map_err(ChildTestError::FindTestExecutable)?;
    let mut command = Command::new(executable);
    let _configured_command = command
        .args(["--exact", &test, "--test-threads=1"])
        .env(CHILD_MARKER, "1")
        .stderr(Stdio::inherit());
    set_up(&mut command);
    let result = command.output().map_err(ChildTestError::RunChildTest)?;
    let summary = String::from_utf8_lossy(&result.stdout);
    if !result.status.success() {
        eprint!("{summary}");
        return Err(ChildTestError::ChildTestFailed(result.status));
    }
    if !summary
        .lines()
        .any(|line| line.starts_with("test result: ok. 1 passed;"))
    {
        eprint!("{summary}");
        return Err(ChildTestError::ChildTestNotRunOnce(test));
    }
    Ok(())
}

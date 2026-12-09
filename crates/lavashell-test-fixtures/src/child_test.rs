// SPDX-License-Identifier: GPL-3.0-only
use std::io;
use std::process::{Child, Command, ExitStatus, Stdio};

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

pub struct RunningChildTest {
    test: String,
    child: Child,
}

#[must_use]
pub fn running_as_child() -> bool {
    std::env::var_os(CHILD_MARKER).is_some()
}

pub fn run_in_child(
    set_up: impl FnOnce(&mut Command) -> &mut Command,
) -> Result<(), ChildTestError> {
    spawn_in_child(set_up)?.finish()
}

pub fn spawn_in_child(
    set_up: impl FnOnce(&mut Command) -> &mut Command,
) -> Result<RunningChildTest, ChildTestError> {
    let test = std::thread::current()
        .name()
        .ok_or(ChildTestError::UnnamedTestThread)?
        .to_owned();
    let executable = std::env::current_exe().map_err(ChildTestError::FindTestExecutable)?;
    let mut command = Command::new(executable);
    let child = set_up(
        command
            .args(["--exact", &test, "--test-threads=1"])
            .env(CHILD_MARKER, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )
    .spawn()
    .map_err(ChildTestError::RunChildTest)?;
    Ok(RunningChildTest { test, child })
}

impl RunningChildTest {
    #[must_use]
    pub fn process(&self) -> &Child {
        &self.child
    }

    pub fn finish(mut self) -> Result<(), ChildTestError> {
        let summary = (self.child.stdout.take())
            .map(io::read_to_string)
            .transpose()
            .map_err(ChildTestError::RunChildTest)?
            .unwrap_or_default();
        let status = self.child.wait().map_err(ChildTestError::RunChildTest)?;
        if !status.success() {
            eprint!("{summary}");
            return Err(ChildTestError::ChildTestFailed(status));
        }
        if !summary
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed;"))
        {
            eprint!("{summary}");
            return Err(ChildTestError::ChildTestNotRunOnce(self.test.clone()));
        }
        Ok(())
    }

    pub fn kill(mut self) -> io::Result<ExitStatus> {
        self.end()
    }

    fn end(&mut self) -> io::Result<ExitStatus> {
        self.child.kill()?;
        self.child.wait()
    }
}

impl Drop for RunningChildTest {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        if let Err(error) = self.end() {
            eprintln!("cannot end the child run of {}: {error}", self.test);
        }
    }
}

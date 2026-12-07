// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::shell::bash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::TempDir;

const PASSING_CRATE: &str = "lavashell-fixture-passing";
const FAILING_CRATE: &str = "lavashell-fixture-failing";
const GPU_CRATES: [&str; 2] = [PASSING_CRATE, FAILING_CRATE];
const RUNNER_NAME: &str = "lavashell-gpu-tests";
const SUITE_BINARY: &str = "fixture-tests";
const RECORDS_VARIABLE: &str = "LAVASHELL_FIXTURE_RECORDS";
const SEPARATOR: &str = "--";
const TEST_ARGUMENTS: [&str; 2] = ["--exact", "fixture::test"];
const FAILED_RUN: i32 = 1;
const REJECTED_INVOCATION: i32 = 2;
const EXECUTABLE: u32 = 0o755;

#[derive(Serialize)]
struct RunnerArguments<'fixture> {
    suites: &'fixture Path,
    crates: [&'static str; 2],
}

#[derive(Deserialize)]
struct Runner {
    script: String,
}

struct SuiteRecord {
    directory: PathBuf,
    arguments: Vec<String>,
}

struct RunnerFixture {
    directory: TempDir,
    runner: Runner,
}

impl RunnerFixture {
    fn new() -> Result<Self, FixtureError> {
        let directory = tempfile::tempdir()?;
        let suites = directory.path().join("suites");
        for crate_name in GPU_CRATES {
            let exit_status = i32::from(crate_name == FAILING_CRATE);
            let suite = suites.join(crate_name).join(SUITE_BINARY);
            fs::create_dir_all(suites.join(crate_name))?;
            fs::write(
                &suite,
                format!(
                    "#!/bin/sh\n{{ pwd; printf '%s\\n' \"$@\"; }} > \"${RECORDS_VARIABLE}/{crate_name}\"\nexit {exit_status}\n"
                ),
            )?;
            fs::set_permissions(&suite, fs::Permissions::from_mode(EXECUTABLE))?;
        }
        fs::create_dir(directory.path().join("records"))?;
        fs::create_dir(directory.path().join("scratch"))?;
        let runner = evaluate(
            "gpu-test-runner.nix",
            &RunnerArguments {
                suites: &suites,
                crates: GPU_CRATES,
            },
        )?;
        Ok(Self { directory, runner })
    }

    fn records(&self) -> PathBuf {
        self.directory.path().join("records")
    }

    fn scratch_parent(&self) -> PathBuf {
        self.directory.path().join("scratch")
    }

    fn run(&self, arguments: &[&str]) -> Result<Output, FixtureError> {
        Ok(bash(&self.runner.script)
            .arg(RUNNER_NAME)
            .args(arguments)
            .env(RECORDS_VARIABLE, self.records())
            .env("TMPDIR", self.scratch_parent())
            .output()?)
    }

    fn record_of(&self, crate_name: &str) -> Result<Option<SuiteRecord>, FixtureError> {
        let path = self.records().join(crate_name);
        if !path.exists() {
            return Ok(None);
        }
        let content = fs::read_to_string(path)?;
        let mut lines = content.lines().map(str::to_owned);
        Ok(lines.next().map(|directory| SuiteRecord {
            directory: PathBuf::from(directory),
            arguments: lines.collect(),
        }))
    }

    fn crates_that_ran(&self) -> Result<BTreeSet<String>, FixtureError> {
        fs::read_dir(self.records())?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    }
}

#[test]
fn every_gpu_crate_runs_without_a_selection_and_one_failing_binary_fails_the_run()
-> Result<(), FixtureError> {
    let fixture = RunnerFixture::new()?;
    let output = fixture.run(&[])?;
    assert_eq!(output.status.code(), Some(FAILED_RUN));
    for crate_name in GPU_CRATES {
        assert!(fixture.record_of(crate_name)?.is_some(), "{crate_name}");
    }
    Ok(())
}

#[test]
fn a_selected_crate_runs_alone_with_the_arguments_after_the_separator() -> Result<(), FixtureError>
{
    let fixture = RunnerFixture::new()?;
    let output = fixture.run(&[&[PASSING_CRATE, SEPARATOR], TEST_ARGUMENTS.as_slice()].concat())?;
    assert!(output.status.success());
    let record = fixture.record_of(PASSING_CRATE)?;
    assert_eq!(
        record.map(|record| record.arguments),
        Some(TEST_ARGUMENTS.map(str::to_owned).to_vec())
    );
    assert!(fixture.record_of(FAILING_CRATE)?.is_none());
    Ok(())
}

#[test]
fn a_name_outside_the_gpu_crates_is_rejected_before_any_test_runs() -> Result<(), FixtureError> {
    for name in ["..", ".", "lavashell-fixture-unknown", ""] {
        let fixture = RunnerFixture::new()?;
        let output = fixture.run(&[name])?;
        assert_eq!(output.status.code(), Some(REJECTED_INVOCATION), "{name}");
        assert_eq!(fixture.crates_that_ran()?, BTreeSet::new(), "{name}");
    }
    Ok(())
}

#[test]
fn a_test_argument_before_the_separator_is_rejected_before_any_test_runs()
-> Result<(), FixtureError> {
    let fixture = RunnerFixture::new()?;
    let output = fixture.run(&TEST_ARGUMENTS)?;
    assert_eq!(output.status.code(), Some(REJECTED_INVOCATION));
    assert_eq!(fixture.crates_that_ran()?, BTreeSet::new());
    Ok(())
}

#[test]
fn help_names_every_gpu_crate_without_running_tests() -> Result<(), FixtureError> {
    let fixture = RunnerFixture::new()?;
    let output = fixture.run(&["--help"])?;
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for crate_name in GPU_CRATES {
        assert!(help.contains(crate_name), "{crate_name}");
    }
    assert_eq!(fixture.crates_that_ran()?, BTreeSet::new());
    Ok(())
}

#[test]
fn each_binary_runs_in_scratch_space_that_is_removed_when_the_run_ends() -> Result<(), FixtureError>
{
    let fixture = RunnerFixture::new()?;
    let output = fixture.run(&[])?;
    assert_eq!(output.status.code(), Some(FAILED_RUN));
    let scratch_parent = fs::canonicalize(fixture.scratch_parent())?;
    for crate_name in GPU_CRATES {
        let record = fixture.record_of(crate_name)?;
        assert!(
            record.is_some_and(|record| record.directory.starts_with(&scratch_parent)),
            "{crate_name}"
        );
    }
    assert!(fs::read_dir(&scratch_parent)?.next().is_none());
    Ok(())
}

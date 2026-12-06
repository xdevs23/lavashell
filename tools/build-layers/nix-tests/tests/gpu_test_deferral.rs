// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::shell::bash_without_options;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::TempDir;

const DEFERRED_CRATE: &str = "lavashell-fixture-gpu";
const SANDBOXED_CRATE: &str = "lavashell-fixture-sandbox";
const TEST_BINARY: &str = "fixture-tests";
const TEST_BINARY_SOURCE: &str = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$(dirname \"$0\")/ran\"\n";
const TEST_ARGUMENT: &str = "--exact";
const EXECUTABLE: u32 = 0o755;
const EXECUTE_PERMISSIONS: u32 = 0o111;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeferralArguments {
    deferred_crate: &'static str,
}

#[derive(Deserialize)]
struct Deferral {
    suites: String,
    script: String,
}

struct DeferralRun {
    directory: TempDir,
    deferral: Deferral,
    output: Output,
}

impl DeferralRun {
    fn of(
        crate_name: &str,
        output_directory: impl FnOnce(&Path) -> PathBuf,
    ) -> Result<Self, FixtureError> {
        let deferral: Deferral = evaluate(
            "gpu-test-deferral.nix",
            &DeferralArguments {
                deferred_crate: DEFERRED_CRATE,
            },
        )?;
        let directory = tempfile::tempdir()?;
        let binary = directory.path().join(TEST_BINARY);
        fs::write(&binary, TEST_BINARY_SOURCE)?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(EXECUTABLE))?;
        let output = bash_without_options(&deferral.script)
            .arg(TEST_BINARY)
            .arg(&binary)
            .arg(TEST_ARGUMENT)
            .current_dir(directory.path())
            .env("CARGO_PKG_NAME", crate_name)
            .env("out", output_directory(directory.path()))
            .output()?;
        Ok(Self {
            directory,
            deferral,
            output,
        })
    }

    fn output_directory_in(directory: &Path) -> PathBuf {
        directory.join("output")
    }

    fn ran(&self) -> PathBuf {
        self.directory.path().join("ran")
    }

    fn handed_over(&self, crate_name: &str) -> PathBuf {
        Self::output_directory_in(self.directory.path())
            .join(&self.deferral.suites)
            .join(crate_name)
            .join(TEST_BINARY)
    }
}

#[test]
fn the_test_binary_of_a_gpu_crate_is_handed_over_without_running() -> Result<(), FixtureError> {
    let run = DeferralRun::of(DEFERRED_CRATE, DeferralRun::output_directory_in)?;
    assert!(run.output.status.success());
    let handed_over = run.handed_over(DEFERRED_CRATE);
    assert_eq!(fs::read_to_string(&handed_over)?, TEST_BINARY_SOURCE);
    assert_ne!(
        fs::metadata(&handed_over)?.permissions().mode() & EXECUTE_PERMISSIONS,
        0
    );
    assert!(!run.ran().exists());
    Ok(())
}

#[test]
fn a_hand_over_that_cannot_install_the_binary_fails_without_reporting_it()
-> Result<(), FixtureError> {
    let run = DeferralRun::of(DEFERRED_CRATE, |directory| directory.join(TEST_BINARY))?;
    assert!(!run.output.status.success());
    assert_eq!(String::from_utf8_lossy(&run.output.stdout), "");
    assert!(!run.ran().exists());
    Ok(())
}

#[test]
fn the_test_binary_of_another_crate_runs_with_its_arguments() -> Result<(), FixtureError> {
    let run = DeferralRun::of(SANDBOXED_CRATE, DeferralRun::output_directory_in)?;
    assert!(run.output.status.success());
    assert_eq!(fs::read_to_string(run.ran())?, format!("{TEST_ARGUMENT}\n"));
    assert!(!run.handed_over(SANDBOXED_CRATE).exists());
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
mod fake_sdk;

use super::{ProbeSettings, probe_emulator};
use crate::device_log::{DeviceLogNotice, ProbeConclusion};
use crate::error::{DeviceCommandError, DeviceStep, RoundTripError};
use crate::run_log::RunLog;
use fake_sdk::{
    ABI, AdbReply, DEVICE_LOG, FakeAdb, FakeSdkError, PASSING_RESULT, create_emulator_sdk,
};
use lavashell_process_scope::ProcessExit;
use std::fs;
use std::io;
use std::path::PathBuf;
use tempfile::TempDir;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    RoundTrip(#[from] RoundTripError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    FakeSdk(#[from] FakeSdkError),
}

struct Probe {
    conclusion: ProbeConclusion,
    results: TempDir,
}

impl Probe {
    fn output(&self) -> PathBuf {
        self.results.path().join("probe.json")
    }

    fn device_log(&self) -> PathBuf {
        self.output().with_extension("logcat")
    }
}

fn probe_with(adb: FakeAdb) -> Result<Probe, TestError> {
    let sdk = create_emulator_sdk(adb)?;
    let results = tempfile::tempdir()?;
    let work = tempfile::tempdir()?;
    let settings = ProbeSettings {
        emulator_sdk: sdk.path().to_owned(),
        abi: ABI.to_owned(),
        gpu_mode: "swiftshader_indirect".to_owned(),
        runner: "probe/.Runner".to_owned(),
        output: Some(results.path().join("probe.json")),
    };
    let log = RunLog::create()?;
    let conclusion = probe_emulator(&settings, &work.path().join("probe.apk"), work.path(), &log)?;
    Ok(Probe {
        conclusion,
        results,
    })
}

fn failed_command_of(step: DeviceStep) -> impl Fn(&RoundTripError) -> bool {
    move |failure| {
        matches!(
            failure,
            RoundTripError::Device {
                step: failed,
                source: DeviceCommandError::CommandFailed {
                    exit: ProcessExit::Code(1),
                    ..
                },
            } if *failed == step
        )
    }
}

fn assert_saved_beside_output(probe: &Probe) -> Result<(), TestError> {
    assert!(
        matches!(&probe.conclusion.device_log, Some(DeviceLogNotice::Saved(path)) if *path == probe.device_log()),
        "{:?}",
        probe.conclusion.device_log
    );
    assert_eq!(fs::read_to_string(probe.device_log())?, DEVICE_LOG);
    Ok(())
}

#[test]
fn a_failed_install_saves_the_device_log_and_keeps_the_install_failure() -> Result<(), TestError> {
    let probe = probe_with(FakeAdb {
        install: AdbReply::Fails,
        ..FakeAdb::passing()
    })?;
    assert!(
        probe
            .conclusion
            .result
            .as_ref()
            .is_err_and(failed_command_of(DeviceStep::InstallPackage))
    );
    assert_saved_beside_output(&probe)
}

#[test]
fn a_failed_unlock_wait_on_an_online_device_saves_the_device_log() -> Result<(), TestError> {
    let probe = probe_with(FakeAdb {
        unlock_wait: AdbReply::Fails,
        ..FakeAdb::passing()
    })?;
    assert!(
        probe
            .conclusion
            .result
            .as_ref()
            .is_err_and(failed_command_of(DeviceStep::WaitForBoot))
    );
    assert_saved_beside_output(&probe)
}

#[test]
fn a_refused_transition_animation_setting_saves_the_device_log_and_keeps_its_failure()
-> Result<(), TestError> {
    let probe = probe_with(FakeAdb {
        transition_animations: AdbReply::Fails,
        ..FakeAdb::passing()
    })?;
    assert!(
        probe
            .conclusion
            .result
            .as_ref()
            .is_err_and(failed_command_of(DeviceStep::TurnOffTransitionAnimations))
    );
    assert_saved_beside_output(&probe)
}

#[test]
fn a_mismatching_round_trip_publishes_the_results_and_saves_the_device_log() -> Result<(), TestError>
{
    let mismatch = r#"{"step":"Resize","matches":false,"evidence":{}}"#;
    let probe = probe_with(FakeAdb {
        instrumentation: AdbReply::Prints(mismatch),
        ..FakeAdb::passing()
    })?;
    assert!(matches!(
        &probe.conclusion.result,
        Err(RoundTripError::RoundTripsFailed { steps }) if steps == &["Resize"]
    ));
    assert_eq!(fs::read_to_string(probe.output())?, format!("{mismatch}\n"));
    assert_saved_beside_output(&probe)
}

#[test]
fn an_unreadable_device_log_is_reported_beside_the_probe_failure_it_does_not_replace()
-> Result<(), TestError> {
    let probe = probe_with(FakeAdb {
        install: AdbReply::Fails,
        device_log: AdbReply::Fails,
        ..FakeAdb::passing()
    })?;
    assert!(
        probe
            .conclusion
            .result
            .as_ref()
            .is_err_and(failed_command_of(DeviceStep::InstallPackage))
    );
    assert!(matches!(
        &probe.conclusion.device_log,
        Some(DeviceLogNotice::Unsaved(unsaved)) if failed_command_of(DeviceStep::ReadDeviceLog)(unsaved)
    ));
    Ok(())
}

#[test]
fn an_emulator_ending_during_the_round_trips_ends_the_wait_without_reading_the_device_log()
-> Result<(), TestError> {
    let probe = probe_with(FakeAdb {
        instrumentation: AdbReply::EndsTheEmulator,
        ..FakeAdb::passing()
    })?;
    assert!(matches!(
        probe.conclusion.result,
        Err(RoundTripError::Device {
            step: DeviceStep::RunInstrumentation,
            source: DeviceCommandError::EmulatorExited,
        })
    ));
    assert!(probe.conclusion.device_log.is_none());
    assert!(!probe.device_log().try_exists()?);
    Ok(())
}

#[test]
fn passing_round_trips_publish_their_results() -> Result<(), TestError> {
    let probe = probe_with(FakeAdb::passing())?;
    assert!(probe.conclusion.result.is_ok());
    assert!(probe.conclusion.device_log.is_none());
    assert_eq!(
        fs::read_to_string(probe.output())?,
        format!("{PASSING_RESULT}\n")
    );
    Ok(())
}

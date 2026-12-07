// SPDX-License-Identifier: GPL-3.0-only
use super::{DeviceLogDestination, ProbeConclusion};
use crate::error::{DeviceCommandError, DeviceStep, FileOperation, RoundTripError};
use std::io;
use std::path::{Path, PathBuf};

fn round_trips_failed() -> RoundTripError {
    RoundTripError::RoundTripsFailed {
        steps: vec!["Resize".to_owned()],
    }
}

fn instrumentation_ended_by(source: DeviceCommandError) -> RoundTripError {
    RoundTripError::Device {
        step: DeviceStep::RunInstrumentation,
        source,
    }
}

#[test]
fn without_an_output_a_failed_probe_keeps_the_device_log_in_a_temporary_file() {
    assert_eq!(
        DeviceLogDestination::for_probe(None, &Err(round_trips_failed())),
        Some(DeviceLogDestination::KeptTemporary)
    );
}

#[test]
fn without_an_output_a_passing_probe_saves_no_device_log() {
    assert_eq!(DeviceLogDestination::for_probe(None, &Ok(())), None);
}

#[test]
fn with_an_output_the_device_log_lies_beside_it_whether_the_probe_passed_or_failed() {
    for probe in [Ok(()), Err(round_trips_failed())] {
        assert_eq!(
            DeviceLogDestination::for_probe(Some(Path::new("results/probe.json")), &probe),
            Some(DeviceLogDestination::BesideOutput(PathBuf::from(
                "results/probe.logcat"
            )))
        );
    }
}

#[test]
fn no_device_log_is_read_once_the_emulator_or_the_adb_server_ended() {
    for output in [None, Some(Path::new("probe.json"))] {
        for ended in [
            DeviceCommandError::EmulatorExited,
            DeviceCommandError::AdbServerExited,
        ] {
            assert_eq!(
                DeviceLogDestination::for_probe(output, &Err(instrumentation_ended_by(ended))),
                None
            );
        }
    }
}

#[test]
fn a_passing_probe_fails_when_its_device_log_cannot_be_saved() {
    let unsaved = RoundTripError::file(FileOperation::Write, "probe.logcat")(io::Error::from(
        io::ErrorKind::PermissionDenied,
    ));
    let conclusion = ProbeConclusion::new(Ok(()), Some(Err(unsaved)));
    assert!(matches!(
        conclusion.result,
        Err(RoundTripError::File {
            operation: FileOperation::Write,
            ..
        })
    ));
    assert!(conclusion.device_log.is_none());
}

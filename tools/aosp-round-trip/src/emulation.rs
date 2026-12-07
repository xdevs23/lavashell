// SPDX-License-Identifier: GPL-3.0-only
use crate::device::{SystemImage, prepare_device};
use crate::device_log::{DeviceLogDestination, ProbeConclusion};
use crate::emulated_device::{EmulatedDevice, OnlineDevice};
use crate::error::{FileOperation, RoundTripError};
use crate::instrumentation::{RoundTripResult, json_lines, read_results};
use crate::package_alignment::PackageAlignment;
use crate::run_log::RunLog;
use crate::signed_package::{BuildTools, sign_package};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

pub struct RoundTripSettings {
    pub unsigned_package: PathBuf,
    pub build_tools: BuildTools,
    pub alignment: PackageAlignment,
    pub work_parent: PathBuf,
    pub probe: ProbeSettings,
}

pub struct ProbeSettings {
    pub emulator_sdk: PathBuf,
    pub abi: String,
    pub gpu_mode: String,
    pub runner: String,
    pub output: Option<PathBuf>,
}

pub fn run_round_trips(settings: &RoundTripSettings) -> Result<(), RoundTripError> {
    let work = tempfile::Builder::new()
        .prefix("lavashell-emulator-")
        .tempdir_in(&settings.work_parent)
        .map_err(RoundTripError::file(
            FileOperation::CreateTemporary,
            &settings.work_parent,
        ))?;
    let log = RunLog::create()?;
    emulate(settings, work.path(), &log).inspect_err(|_failure| log.keep_and_print_path())
}

fn publish_results(
    results: &[RoundTripResult],
    output: Option<&Path>,
) -> Result<(), RoundTripError> {
    let document = json_lines(results)?;
    print!("{document}");
    if let Some(output) = output {
        fs::write(output, &document).map_err(RoundTripError::file(FileOperation::Write, output))?;
    }
    let steps: Vec<String> = results
        .iter()
        .filter(|result| result.failed())
        .map(|result| result.step.clone())
        .collect();
    if steps.is_empty() {
        Ok(())
    } else {
        Err(RoundTripError::RoundTripsFailed { steps })
    }
}

fn emulate(settings: &RoundTripSettings, work: &Path, log: &RunLog) -> Result<(), RoundTripError> {
    let package = work.join("probe.apk");
    sign_package(
        &settings.build_tools,
        settings.alignment,
        &settings.unsigned_package,
        &package,
    )?;
    probe_emulator(&settings.probe, &package, work, log)?.report()
}

fn probe_emulator(
    settings: &ProbeSettings,
    package: &Path,
    work: &Path,
    log: &RunLog,
) -> Result<ProbeConclusion, RoundTripError> {
    let image = SystemImage {
        emulator_sdk: &settings.emulator_sdk,
        abi: &settings.abi,
    };
    let environment = prepare_device(work, &image, &settings.gpu_mode)?;
    let device =
        EmulatedDevice::start(&settings.emulator_sdk, &settings.gpu_mode, environment, log)?
            .wait_until_online()?;
    let output = settings.output.as_deref();
    let probe = probe_device(&device, package, &settings.runner, work)
        .and_then(|results| publish_results(&results, output));
    let saved_log = DeviceLogDestination::for_probe(output, &probe)
        .map(|destination| destination.save(&device));
    Ok(ProbeConclusion::new(probe, saved_log))
}

fn probe_device(
    device: &OnlineDevice<'_>,
    package: &Path,
    runner: &str,
    work: &Path,
) -> Result<Vec<RoundTripResult>, RoundTripError> {
    device.wait_until_unlocked()?;
    device.turn_off_transition_animations()?;
    device.install(package)?;
    let printed_path = work.join("instrumentation-output");
    let printed_file = File::create(&printed_path)
        .map_err(RoundTripError::file(FileOperation::Write, &printed_path))?;
    device.run_instrumentation(runner, printed_file)?;
    let printed = fs::read(&printed_path)
        .map_err(RoundTripError::file(FileOperation::Read, &printed_path))?;
    read_results(&String::from_utf8(printed).map_err(RoundTripError::InstrumentationEncoding)?)
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use crate::adb::AdbServer;
use crate::device::DeviceEnvironment;
use crate::emulator::start_emulator;
use crate::error::{DeviceCommandError, DeviceStep, RoundTripError};
use crate::run_log::RunLog;
use lavashell_process_scope::{CommandLine, ScopedChild, first_ready};
use std::ffi::OsStr;
use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};

const USER_UNLOCKED_EVENT: &str = "uc_finish_user_unlocking";
const TRANSITION_ANIMATION_SCALE: &str = "transition_animation_scale";

#[derive(Clone, Copy)]
enum DeviceEvent {
    EmulatorExited,
    AdbServerExited,
    CommandEnded,
}

pub struct EmulatedDevice<'log> {
    emulator: ScopedChild,
    adb: AdbServer,
    log: &'log RunLog,
}

pub struct OnlineDevice<'log>(EmulatedDevice<'log>);

impl<'log> EmulatedDevice<'log> {
    pub fn start(
        emulator_sdk: &Path,
        gpu_mode: &str,
        environment: DeviceEnvironment,
        log: &'log RunLog,
    ) -> Result<Self, RoundTripError> {
        let adb = AdbServer::start(&emulator_sdk.join("platform-tools/adb"), environment, log)?;
        let emulator = start_emulator(emulator_sdk, gpu_mode, adb.environment(), log)?;
        Ok(Self { emulator, adb, log })
    }

    pub fn wait_until_online(self) -> Result<OnlineDevice<'log>, RoundTripError> {
        self.run_adb(DeviceStep::WaitForBoot, ["wait-for-device"])?;
        Ok(OnlineDevice(self))
    }

    fn run_adb(
        &self,
        step: DeviceStep,
        arguments: impl IntoIterator<Item = impl AsRef<OsStr>>,
    ) -> Result<(), RoundTripError> {
        self.run_adb_writing(step, arguments, self.log.duplicate_handle()?)
    }

    fn run_adb_writing(
        &self,
        step: DeviceStep,
        arguments: impl IntoIterator<Item = impl AsRef<OsStr>>,
        output: File,
    ) -> Result<(), RoundTripError> {
        let mut command = self.adb.client();
        let _configured = command
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(self.log.duplicate_handle()?);
        self.watch(&mut command)
            .map_err(|source| RoundTripError::Device { step, source })
    }

    fn watch(&self, command: &mut Command) -> Result<(), DeviceCommandError> {
        let running = ScopedChild::spawn(command)?;
        let event = first_ready(&[
            (self.emulator.exit_event(), DeviceEvent::EmulatorExited),
            (self.adb.exit_event(), DeviceEvent::AdbServerExited),
            (running.exit_event(), DeviceEvent::CommandEnded),
        ])?;
        match event {
            DeviceEvent::EmulatorExited => Err(DeviceCommandError::EmulatorExited),
            DeviceEvent::AdbServerExited => Err(DeviceCommandError::AdbServerExited),
            DeviceEvent::CommandEnded => {
                let exit = running.wait()?;
                if exit.success() {
                    Ok(())
                } else {
                    Err(DeviceCommandError::CommandFailed {
                        command: CommandLine::from(&*command),
                        exit,
                    })
                }
            }
        }
    }
}

impl OnlineDevice<'_> {
    pub fn wait_until_unlocked(&self) -> Result<(), RoundTripError> {
        self.0.run_adb(
            DeviceStep::WaitForBoot,
            [
                "shell",
                "logcat",
                "-b",
                "events",
                "-m",
                "1",
                "-s",
                USER_UNLOCKED_EVENT,
            ],
        )
    }

    pub fn turn_off_transition_animations(&self) -> Result<(), RoundTripError> {
        self.0.run_adb(
            DeviceStep::TurnOffTransitionAnimations,
            [
                "shell",
                "settings",
                "put",
                "global",
                TRANSITION_ANIMATION_SCALE,
                "0",
            ],
        )
    }

    pub fn install(&self, package: &Path) -> Result<(), RoundTripError> {
        self.0.run_adb(
            DeviceStep::InstallPackage,
            [OsStr::new("install"), OsStr::new("-r"), package.as_os_str()],
        )
    }

    pub fn run_instrumentation(&self, runner: &str, output: File) -> Result<(), RoundTripError> {
        self.0.run_adb_writing(
            DeviceStep::RunInstrumentation,
            ["shell", "am", "instrument", "-w", runner],
            output,
        )
    }

    pub fn write_log(&self, destination: File) -> Result<(), RoundTripError> {
        self.0
            .run_adb_writing(DeviceStep::ReadDeviceLog, ["logcat", "-d"], destination)
    }
}

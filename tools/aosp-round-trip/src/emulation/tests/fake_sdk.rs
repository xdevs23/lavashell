// SPDX-License-Identifier: GPL-3.0-only
use lavashell_process_scope::{ProcessError, run_checked};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

#[derive(Debug, thiserror::Error)]
pub enum FakeSdkError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Process(#[from] ProcessError),
}

#[derive(Clone, Copy)]
pub enum AdbReply {
    Prints(&'static str),
    Fails,
    EndsTheEmulator,
}

#[derive(Clone, Copy)]
pub struct FakeAdb {
    pub unlock_wait: AdbReply,
    pub transition_animations: AdbReply,
    pub install: AdbReply,
    pub instrumentation: AdbReply,
    pub device_log: AdbReply,
}

pub const PASSING_RESULT: &str = r#"{"step":"SolidColor","matches":true,"evidence":{}}"#;
pub const DEVICE_LOG: &str = "I ActivityManager: probe started\n";

impl FakeAdb {
    #[must_use]
    pub fn passing() -> Self {
        Self {
            unlock_wait: AdbReply::Prints(""),
            transition_animations: AdbReply::Prints(""),
            install: AdbReply::Prints("Success\n"),
            instrumentation: AdbReply::Prints(PASSING_RESULT),
            device_log: AdbReply::Prints(DEVICE_LOG),
        }
    }
}

pub const ABI: &str = "x86_64";

pub fn create_emulator_sdk(adb: FakeAdb) -> Result<TempDir, FakeSdkError> {
    let sdk = tempfile::tempdir()?;
    fs::create_dir_all(
        sdk.path()
            .join("system-images/platform-test/default")
            .join(ABI),
    )?;
    let emulator_end = sdk.path().join("emulator-end");
    run_checked(Command::new("mkfifo").arg(&emulator_end))?;
    let replies = [
        ("shell logcat", adb.unlock_wait),
        (
            "shell settings put global transition_animation_scale 0",
            adb.transition_animations,
        ),
        ("install", adb.install),
        ("shell am instrument", adb.instrumentation),
        ("logcat -d", adb.device_log),
    ];
    let branches = replies
        .into_iter()
        .enumerate()
        .map(|(index, (arguments, reply))| {
            let commands = match reply {
                AdbReply::Prints(text) => {
                    let printed = sdk.path().join(format!("reply-{index}"));
                    fs::write(&printed, text)?;
                    format!("cat \"{}\"", printed.display())
                }
                AdbReply::Fails => "echo \"refused: $*\" >&2; exit 1".to_owned(),
                AdbReply::EndsTheEmulator => format!(
                    "echo end > \"{}\"; exec sleep infinity",
                    emulator_end.display()
                ),
            };
            Ok(format!("\"{arguments}\"*) {commands} ;;\n"))
        })
        .collect::<Result<String, io::Error>>()?;
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = -L ]; then exec sleep infinity; fi\nshift 2\ncase \"$*\" in\nwait-for-device) ;;\n{branches}*) echo \"unexpected: $*\" >&2; exit 2 ;;\nesac\n"
    );
    install_executable_from_another_process(sdk.path(), "platform-tools/adb", &script)?;
    install_executable_from_another_process(
        sdk.path(),
        "emulator/emulator",
        &format!("#!/bin/sh\nread ending < \"{}\"\n", emulator_end.display()),
    )?;
    Ok(sdk)
}

fn install_executable_from_another_process(
    sdk: &Path,
    name: &str,
    script: &str,
) -> Result<(), FakeSdkError> {
    let mut source = tempfile::NamedTempFile::new_in(sdk)?;
    source.write_all(script.as_bytes())?;
    run_checked(
        Command::new("install")
            .args(["-D", "-m", "755"])
            .arg(source.path())
            .arg(sdk.join(name)),
    )?;
    Ok(())
}

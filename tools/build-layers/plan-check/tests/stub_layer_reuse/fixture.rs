// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::WORKSPACE;
use clap::ValueEnum;
use lavashell_cargo_model::build_message::BuildKind;
use lavashell_command_output::json::{CommandError, successful_output};
use lavashell_plan_check::stub_layer_reuse::CheckedBuild;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

const STUB_LAYER_PACKAGE: &str = "planning";
const BUILD_SETTING: &str = "PLANNED_BUILD_SETTING";
pub const STUB_LAYER_SETTING: &str = "stub layer";

#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("the checked build {0:?} has no command line value")]
    HiddenCheckedBuild(CheckedBuild),
}

pub struct Workspace(TempDir);

#[derive(Clone, Copy)]
pub enum TargetFlag {
    Absent,
    HostTuple,
}

impl TargetFlag {
    fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Absent => &[],
            Self::HostTuple => &["--target", "host-tuple"],
        }
    }
}

fn cargo_subcommand(build_kind: BuildKind) -> &'static str {
    match build_kind {
        BuildKind::Full => "build",
        BuildKind::CheckOnly => "check",
    }
}

impl Workspace {
    fn new() -> Result<Self, FixtureError> {
        let directory = tempfile::tempdir()?;
        for (relative, contents) in WORKSPACE {
            let path = directory.path().join(relative);
            fs::create_dir_all(path.parent().unwrap_or(directory.path()))?;
            fs::write(path, contents)?;
        }
        Ok(Self(directory))
    }

    fn record_builds(
        &self,
        package: &str,
        build_setting: &str,
        target_flag: TargetFlag,
        build_kinds: &[BuildKind],
        record: &str,
    ) -> Result<PathBuf, FixtureError> {
        let mut messages = Vec::new();
        for build_kind in build_kinds {
            let output = successful_output(
                Command::new(env!("CARGO"))
                    .arg(cargo_subcommand(*build_kind))
                    .args(["--offline", "--message-format=json-render-diagnostics"])
                    .args(["--package", package])
                    .args(target_flag.arguments())
                    .current_dir(self.0.path())
                    .env_remove("CARGO_BUILD_TARGET")
                    .env("CARGO_TARGET_DIR", self.0.path().join("target"))
                    .env(BUILD_SETTING, build_setting),
            )?;
            messages.extend(output.stdout);
        }
        let path = self.0.path().join(record);
        fs::write(&path, messages)?;
        Ok(path)
    }
}

pub struct StubLayer {
    workspace: Workspace,
    target_flag: TargetFlag,
    pub record: PathBuf,
}

impl StubLayer {
    pub fn build(build_kinds: &[BuildKind]) -> Result<Self, FixtureError> {
        Self::build_with(TargetFlag::Absent, build_kinds)
    }

    pub fn build_with(
        target_flag: TargetFlag,
        build_kinds: &[BuildKind],
    ) -> Result<Self, FixtureError> {
        let workspace = Workspace::new()?;
        let record = workspace.record_builds(
            STUB_LAYER_PACKAGE,
            STUB_LAYER_SETTING,
            target_flag,
            build_kinds,
            "stub-layer.jsonl",
        )?;
        Ok(Self {
            workspace,
            target_flag,
            record,
        })
    }

    pub fn check_build_above(
        &self,
        package: &str,
        build_setting: &str,
        build_kinds: &[BuildKind],
    ) -> Result<Command, FixtureError> {
        self.check_build_of_kind_above(CheckedBuild::Consumer, package, build_setting, build_kinds)
    }

    pub fn check_build_of_kind_above(
        &self,
        checked_build: CheckedBuild,
        package: &str,
        build_setting: &str,
        build_kinds: &[BuildKind],
    ) -> Result<Command, FixtureError> {
        let build_record = self.workspace.record_builds(
            package,
            build_setting,
            self.target_flag,
            build_kinds,
            "build.jsonl",
        )?;
        let mut command = Command::new(env!("CARGO_BIN_EXE_lavashell-plan-check"));
        let _command: &mut Command = command
            .arg("--build")
            .arg(build_record)
            .arg("--stub-layer")
            .arg(&self.record)
            .arg("--checked-build")
            .arg(
                checked_build
                    .to_possible_value()
                    .ok_or(FixtureError::HiddenCheckedBuild(checked_build))?
                    .get_name(),
            );
        Ok(command)
    }
}

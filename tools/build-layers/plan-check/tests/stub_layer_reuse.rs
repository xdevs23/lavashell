// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use clap::ValueEnum;
use lavashell_cargo_model::build_message::BuildKind;
use lavashell_command_output::json::{CommandError, successful_output};
use lavashell_plan_check::stub_layer_reuse::CheckedBuild;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use tempfile::TempDir;

const STUB_LAYER_PACKAGE: &str = "planning";
const PLANNED_PACKAGE_ID: &str =
    "registry+https://github.com/rust-lang/crates.io-index#planned@0.1.0";
const BUILD_SETTING: &str = "PLANNED_BUILD_SETTING";
const STUB_LAYER_SETTING: &str = "stub layer";
const BUILD_HOOK_LINE: &str = "Executing cargoBuildHook";
const UNIT_BELOW_STILL_USED: &str =
    "This build still uses the unit of the stub layer next to this one.";
const UNIT_BELOW_NO_LONGER_USED: &str = "This build no longer uses the unit of the stub layer.";
const DEV_SETTINGS: &str =
    "[opt-level = 0, debug = 2, debug-assertions = true, overflow-checks = true, test = false]";
const BUILD_OVERRIDE_SETTINGS: &str =
    "[opt-level = 0, debug = 0, debug-assertions = true, overflow-checks = true, test = false]";
const FULL_BUILD: &[BuildKind] = &[BuildKind::Full];
const CHECK_ONLY_BUILD: &[BuildKind] = &[BuildKind::CheckOnly];
const FULL_AND_CHECK_ONLY_BUILDS: &[BuildKind] = &BuildKind::ALL;
const WORKSPACE: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"planning\", \"reusing\", \"recompiling\", \"widening\", \"building\", \"extending\", \"doubling\"]\nresolver = \"3\"\n",
    ),
    (
        ".cargo/config.toml",
        concat!(
            "[source.crates-io]\nreplace-with = \"fixture-vendor\"\n",
            "[source.fixture-vendor]\ndirectory = \"vendor\"\n",
        ),
    ),
    (
        "vendor/planned/Cargo.toml",
        concat!(
            "[package]\nname = \"planned\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[features]\nunplanned = []\n",
            "[dependencies]\nshared = \"0.1.0\"\n",
        ),
    ),
    (
        "vendor/planned/.cargo-checksum.json",
        "{\"files\":{},\"package\":null}",
    ),
    (
        "vendor/planned/build.rs",
        "fn main() {\n    println!(\"cargo::rerun-if-env-changed=PLANNED_BUILD_SETTING\");\n}\n",
    ),
    ("vendor/planned/src/lib.rs", ""),
    (
        "vendor/shared/Cargo.toml",
        concat!(
            "[package]\nname = \"shared\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[features]\nwidened = []\n",
        ),
    ),
    (
        "vendor/shared/.cargo-checksum.json",
        "{\"files\":{},\"package\":null}",
    ),
    ("vendor/shared/src/lib.rs", ""),
    (
        "planning/Cargo.toml",
        concat!(
            "[package]\nname = \"planning\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("planning/src/lib.rs", ""),
    (
        "reusing/Cargo.toml",
        concat!(
            "[package]\nname = \"reusing\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("reusing/src/lib.rs", ""),
    (
        "recompiling/Cargo.toml",
        concat!(
            "[package]\nname = \"recompiling\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = { version = \"0.1.0\", features = [\"unplanned\"] }\n",
        ),
    ),
    ("recompiling/src/lib.rs", ""),
    (
        "widening/Cargo.toml",
        concat!(
            "[package]\nname = \"widening\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "shared = { version = \"0.1.0\", features = [\"widened\"] }\n",
        ),
    ),
    ("widening/src/lib.rs", ""),
    (
        "building/Cargo.toml",
        concat!(
            "[package]\nname = \"building\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[build-dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("building/build.rs", "fn main() {}\n"),
    ("building/src/lib.rs", ""),
    (
        "extending/Cargo.toml",
        concat!(
            "[package]\nname = \"extending\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "[build-dependencies]\nplanned = { version = \"0.1.0\", features = [\"unplanned\"] }\n",
        ),
    ),
    ("extending/build.rs", "fn main() {}\n"),
    ("extending/src/lib.rs", ""),
    (
        "doubling/Cargo.toml",
        concat!(
            "[package]\nname = \"doubling\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "[build-dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("doubling/build.rs", "fn main() {}\n"),
    ("doubling/src/lib.rs", ""),
];

#[derive(Debug, thiserror::Error)]
enum FixtureError {
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("the checked build {0:?} has no command line value")]
    HiddenCheckedBuild(CheckedBuild),
}

struct Workspace(TempDir);

#[derive(Clone, Copy)]
enum TargetFlag {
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

struct StubLayer {
    workspace: Workspace,
    target_flag: TargetFlag,
    record: PathBuf,
}

impl StubLayer {
    fn build(build_kinds: &[BuildKind]) -> Result<Self, FixtureError> {
        Self::build_with(TargetFlag::Absent, build_kinds)
    }

    fn build_with(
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

    fn check_build_above(
        &self,
        package: &str,
        build_setting: &str,
        build_kinds: &[BuildKind],
    ) -> Result<Command, FixtureError> {
        self.check_build_of_kind_above(CheckedBuild::Consumer, package, build_setting, build_kinds)
    }

    fn check_build_of_kind_above(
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

fn assert_refused(check: &Output, report: &str) {
    let errors = String::from_utf8_lossy(&check.stderr);
    assert!(!check.status.success(), "{errors}");
    assert!(errors.contains(report), "{errors}");
}

fn other_hash_report(stub_layer: &StubLayer, unit_below_use: &str) -> String {
    format!(
        "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
         under another hash than the unit with the same profile and features that the stub layer recorded in {} \
         built in this kind of build. {unit_below_use} The build records name no platform for a unit, so the plan \
         check cannot tell whether this build needs the target for a platform that the stub layer did not build it \
         for, or the dependencies used by the target resolved differently. Cargo compiled this unit in a full build.",
        stub_layer.record.display()
    )
}

fn assert_text_line_refused(line_number: fn(usize) -> usize) -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let recorded = fs::read_to_string(&stub_layer.record)?;
    let mut lines: Vec<&str> = recorded.lines().collect();
    let line = line_number(lines.len());
    lines.insert(line - 1, BUILD_HOOK_LINE);
    fs::write(&stub_layer.record, lines.join("\n"))?;
    let check = stub_layer
        .check_build_above("reusing", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "line {line} of {} is not a cargo message",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_first_record_line_that_is_not_a_cargo_message_fails_the_check() -> Result<(), FixtureError> {
    assert_text_line_refused(|_| 1)
}

#[test]
fn a_record_line_amid_cargo_messages_that_is_not_one_fails_the_check() -> Result<(), FixtureError> {
    assert_text_line_refused(|count| count / 2 + 1)
}

#[test]
fn a_build_reusing_the_planned_third_party_units_passes() -> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?.check_build_above(
            "reusing",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?,
    )?;
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_with_other_features_fails() -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("recompiling", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features \
             [unplanned], which the stub layer recorded in {} built only with other features in this kind of build. \
             This build no longer uses the unit of the stub layer. Cargo compiled this unit in a full build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_under_an_unplanned_profile_fails() -> Result<(), FixtureError>
{
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("building", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
             under the profile settings {BUILD_OVERRIDE_SETTINGS}. The stub layer recorded in {} built that target \
             in this kind of build only under the profile settings {DEV_SETTINGS}. \
             Cargo compiled this unit in a full build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_unit_again_fails() -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("reusing", "changed", FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
             again, although the stub layer recorded in {} built that same unit under the same hash. \
             Cargo compiled this unit in a full build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_build_resolving_the_dependencies_of_a_planned_unit_differently_fails()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("widening", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &other_hash_report(&stub_layer, UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_for_the_host_too_fails_without_naming_one_cause()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("doubling", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &other_hash_report(&stub_layer, UNIT_BELOW_STILL_USED),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_only_for_the_host_fails_without_naming_one_cause()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("building", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &other_hash_report(&stub_layer, UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_build_script_copy_of_a_planned_crate_with_other_features_fails()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("extending", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target build-script-build of {PLANNED_PACKAGE_ID} with the features \
             [unplanned], which the stub layer recorded in {} built only with other features in this kind of build. \
             {UNIT_BELOW_STILL_USED} Cargo compiled this unit in a full build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn the_check_reports_a_planned_unit_compiled_again_in_both_builds_once() -> Result<(), FixtureError>
{
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_above("reusing", "changed", FULL_AND_CHECK_ONLY_BUILDS)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
             again, although the stub layer recorded in {} built that same unit under the same hash. \
             Cargo compiled this unit in a full build and in a check-only build.",
            stub_layer.record.display()
        ),
    );
    let unit = format!("the target planned of {PLANNED_PACKAGE_ID}");
    assert_eq!(
        String::from_utf8_lossy(&check.stderr)
            .lines()
            .filter(|line| line.contains(&unit))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn a_check_only_build_of_a_unit_the_stub_layer_built_only_fully_fails_as_unplanned()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_BUILD)?;
    let check = stub_layer
        .check_build_above("reusing", STUB_LAYER_SETTING, CHECK_ONLY_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
             under the profile settings {DEV_SETTINGS}. The stub layer recorded in {} never built that target \
             in this kind of build. Cargo compiled this unit in a check-only build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_stub_layer_compiling_a_planned_crate_under_an_unplanned_profile_passes()
-> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?.check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "building",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?,
    )?;
    Ok(())
}

#[test]
fn a_stub_layer_compiling_a_crate_below_with_other_features_fails() -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "recompiling",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &format!(
            "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features \
             [unplanned], which the stub layer recorded in {} built only with other features in this kind of build. \
             This build no longer uses the unit of the stub layer. Cargo compiled this unit in a full build.",
            stub_layer.record.display()
        ),
    );
    Ok(())
}

#[test]
fn a_stub_layer_adding_a_build_dependency_copy_of_a_crate_below_with_other_features_passes()
-> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?.check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "extending",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?,
    )?;
    Ok(())
}

#[test]
fn a_stub_layer_adding_a_host_copy_of_a_crate_below_passes() -> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build_with(TargetFlag::HostTuple, FULL_AND_CHECK_ONLY_BUILDS)?
            .check_build_of_kind_above(
                CheckedBuild::StubLayer,
                "doubling",
                STUB_LAYER_SETTING,
                FULL_BUILD,
            )?,
    )?;
    Ok(())
}

#[test]
fn a_stub_layer_compiling_a_crate_below_only_for_the_host_fails_without_naming_one_cause()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "building",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &other_hash_report(&stub_layer, UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

#[test]
fn a_stub_layer_checking_a_unit_the_stub_layer_below_built_only_fully_passes()
-> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build(FULL_BUILD)?.check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "reusing",
            STUB_LAYER_SETTING,
            CHECK_ONLY_BUILD,
        )?,
    )?;
    Ok(())
}

#[test]
fn a_stub_layer_resolving_the_dependencies_of_a_unit_below_differently_fails()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(FULL_AND_CHECK_ONLY_BUILDS)?;
    let check = stub_layer
        .check_build_of_kind_above(
            CheckedBuild::StubLayer,
            "widening",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &other_hash_report(&stub_layer, UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

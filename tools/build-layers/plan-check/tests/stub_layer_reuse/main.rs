// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod fixture;
mod workspace;

use fixture::{FixtureError, STUB_LAYER_SETTING, StubLayer, TargetFlag, Workspace};
use lavashell_cargo_model::build_message::BuildKind;
use lavashell_command_output::json::successful_output;
use lavashell_plan_check::stub_layer_reuse::CheckedBuild;
use std::fs;
use std::path::Path;
use std::process::Output;

const PLANNED_PACKAGE_ID: &str =
    "registry+https://github.com/rust-lang/crates.io-index#planned@0.1.0";
const BUILD_HOOK_LINE: &str = "Executing cargoBuildHook";
const UNIT_BELOW_STILL_USED: &str =
    "This build still uses the unit that the stub layer next to this one built.";
const UNIT_BELOW_NO_LONGER_USED: &str =
    "This build no longer uses the unit that the stub layer built.";
const DEV_SETTINGS: &str =
    "[opt-level = 0, debug = 2, debug-assertions = true, overflow-checks = true, test = false]";
const BUILD_OVERRIDE_SETTINGS: &str =
    "[opt-level = 0, debug = 0, debug-assertions = true, overflow-checks = true, test = false]";
const FULL_BUILD: &[BuildKind] = &[BuildKind::Full];
const CHECK_ONLY_BUILD: &[BuildKind] = &[BuildKind::CheckOnly];
const EVERY_BUILD_KIND: &[BuildKind] = &BuildKind::ALL;

fn assert_refused(check: &Output, report: &str) {
    let errors = String::from_utf8_lossy(&check.stderr);
    assert!(!check.status.success(), "{errors}");
    assert!(errors.contains(report), "{errors}");
}

fn other_features_report(
    stub_layer_record: &Path,
    target: &str,
    features: &str,
    unit_below_use: &str,
) -> String {
    format!(
        "This build compiled the target {target} of {PLANNED_PACKAGE_ID} with the features \
         [{features}], which the stub layer recorded in {} built only with other features in this kind of build. \
         {unit_below_use} Cargo compiled this unit in a full build.",
        stub_layer_record.display()
    )
}

fn other_hash_report(stub_layer: &StubLayer, unit_below_use: &str) -> String {
    format!(
        "This build compiled the target planned of {PLANNED_PACKAGE_ID} with the features [] \
         under another hash than the unit with the same profile and features that the stub layer recorded in {} \
         built in this kind of build. {unit_below_use} The build records do not contain a platform for each unit, so the plan \
         check cannot tell whether this build needs the target for a platform that the stub layer did not build it \
         for, or the dependencies used by the target resolved differently. Cargo compiled this unit in a full build.",
        stub_layer.record.display()
    )
}

fn assert_text_line_refused(line_number: fn(usize) -> usize) -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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
    let _check: Output =
        successful_output(&mut StubLayer::build(EVERY_BUILD_KIND)?.check_build_above(
            "reusing",
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?)?;
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_with_other_features_fails() -> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
    let check = stub_layer
        .check_build_above("recompiling", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &other_features_report(
            &stub_layer.record,
            "planned",
            "unplanned",
            UNIT_BELOW_NO_LONGER_USED,
        ),
    );
    Ok(())
}

#[test]
fn a_build_compiling_a_planned_crate_under_an_unplanned_profile_fails() -> Result<(), FixtureError>
{
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
    let check = stub_layer
        .check_build_above("extending", STUB_LAYER_SETTING, FULL_BUILD)?
        .output()?;
    assert_refused(
        &check,
        &other_features_report(
            &stub_layer.record,
            "build-script-build",
            "unplanned",
            UNIT_BELOW_STILL_USED,
        ),
    );
    Ok(())
}

#[test]
fn the_check_reports_a_planned_unit_compiled_again_in_both_builds_once() -> Result<(), FixtureError>
{
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
    let check = stub_layer
        .check_build_above("reusing", "changed", EVERY_BUILD_KIND)?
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
        &mut StubLayer::build(EVERY_BUILD_KIND)?.check_build_of_kind_above(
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
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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
        &other_features_report(
            &stub_layer.record,
            "planned",
            "unplanned",
            UNIT_BELOW_NO_LONGER_USED,
        ),
    );
    Ok(())
}

#[test]
fn a_stub_layer_replacing_a_unit_below_in_one_cargo_run_fails_although_an_earlier_run_reuses_it()
-> Result<(), FixtureError> {
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
    let check = stub_layer
        .workspace
        .check_build_above(
            &[&stub_layer.record],
            CheckedBuild::StubLayer,
            &["reusing", "recompiling"],
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &other_features_report(
            &stub_layer.record,
            "planned",
            "unplanned",
            UNIT_BELOW_NO_LONGER_USED,
        ),
    );
    Ok(())
}

#[test]
fn a_stub_layer_adding_a_build_dependency_copy_of_a_crate_below_with_other_features_passes()
-> Result<(), FixtureError> {
    let _check: Output = successful_output(
        &mut StubLayer::build(EVERY_BUILD_KIND)?.check_build_of_kind_above(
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
        &mut StubLayer::build_with(TargetFlag::HostTuple, EVERY_BUILD_KIND)?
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
    let stub_layer = StubLayer::build_with(TargetFlag::HostTuple, EVERY_BUILD_KIND)?;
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
    let stub_layer = StubLayer::build(EVERY_BUILD_KIND)?;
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

#[test]
fn a_stub_layer_adding_a_copy_that_one_stub_layer_below_allows_fails_when_another_refuses_it()
-> Result<(), FixtureError> {
    let workspace = Workspace::new(TargetFlag::HostTuple)?;
    let planning = workspace.record_builds(
        &["planning"],
        STUB_LAYER_SETTING,
        EVERY_BUILD_KIND,
        "planning.jsonl",
    )?;
    let recompiling = workspace.record_builds(
        &["recompiling"],
        STUB_LAYER_SETTING,
        EVERY_BUILD_KIND,
        "recompiling.jsonl",
    )?;
    let check = workspace
        .check_build_above(
            &[&planning, &recompiling],
            CheckedBuild::StubLayer,
            &["doubling"],
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &other_features_report(&recompiling, "planned", "", UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

#[test]
fn a_unit_that_two_stub_layers_refuse_is_reported_with_the_cause_closest_to_the_unit_below()
-> Result<(), FixtureError> {
    let workspace = Workspace::new(TargetFlag::Absent)?;
    let building = workspace.record_builds(
        &["building"],
        STUB_LAYER_SETTING,
        EVERY_BUILD_KIND,
        "building.jsonl",
    )?;
    let planning = workspace.record_builds(
        &["planning"],
        STUB_LAYER_SETTING,
        EVERY_BUILD_KIND,
        "planning.jsonl",
    )?;
    let check = workspace
        .check_build_above(
            &[&building, &planning],
            CheckedBuild::Consumer,
            &["recompiling"],
            STUB_LAYER_SETTING,
            FULL_BUILD,
        )?
        .output()?;
    assert_refused(
        &check,
        &other_features_report(&planning, "planned", "unplanned", UNIT_BELOW_NO_LONGER_USED),
    );
    Ok(())
}

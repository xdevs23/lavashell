// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::repository::copy_repository;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum PackageSet {
    Shared,
    WithoutApproval,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AospArguments {
    root: PathBuf,
    package_set: PackageSet,
}

fn aosp_outputs_evaluated_from(
    package_set: PackageSet,
) -> Result<BTreeMap<String, bool>, FixtureError> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("repository");
    copy_repository(&root)?;
    evaluate("aosp-package-set.nix", &AospArguments { root, package_set })
}

#[test]
fn every_aosp_output_evaluates_from_the_shared_package_set() -> Result<(), FixtureError> {
    let outputs = aosp_outputs_evaluated_from(PackageSet::Shared)?;
    assert!(!outputs.is_empty());
    for (output, evaluates) in outputs {
        assert!(evaluates, "{output}");
    }
    Ok(())
}

#[test]
fn aosp_outputs_take_the_sdk_approval_from_the_given_package_set() -> Result<(), FixtureError> {
    let outputs = aosp_outputs_evaluated_from(PackageSet::WithoutApproval)?;
    assert!(!outputs.is_empty());
    for (output, evaluates) in outputs {
        assert!(!evaluates, "{output}");
    }
    Ok(())
}

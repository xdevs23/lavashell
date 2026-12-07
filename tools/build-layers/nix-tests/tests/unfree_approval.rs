// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum PackageSet {
    Shared,
    EveryLicenseAccepted,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApprovalArguments {
    package_set: PackageSet,
}

fn unfree_packages_evaluated_from(
    package_set: PackageSet,
) -> Result<BTreeMap<String, bool>, FixtureError> {
    evaluate("unfree-approval.nix", &ApprovalArguments { package_set })
}

#[test]
fn the_shared_package_set_refuses_unfree_packages_outside_the_sdk() -> Result<(), FixtureError> {
    let packages = unfree_packages_evaluated_from(PackageSet::Shared)?;
    assert!(!packages.is_empty());
    for (package, evaluates) in packages {
        assert!(!evaluates, "{package}");
    }
    Ok(())
}

#[test]
fn the_refused_packages_evaluate_once_every_license_is_accepted() -> Result<(), FixtureError> {
    let packages = unfree_packages_evaluated_from(PackageSet::EveryLicenseAccepted)?;
    assert!(!packages.is_empty());
    for (package, evaluates) in packages {
        assert!(evaluates, "{package}");
    }
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::cargo_flags::{compiles_tests_only, packages_selected_by};
use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::repository::copy_repository;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const LOADER_DRIVER_VARIABLES: [&str; 5] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
];
const DRIVER_MANIFEST_DIRECTORY: &str = "/share/vulkan/icd.d";

type Environment = BTreeMap<String, String>;

#[derive(Serialize)]
struct TreeArguments {
    root: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckedBuild {
    drv_path: String,
    do_check: bool,
    cargo_test_flags: Vec<String>,
    environment: Environment,
    gpu_test_crates: Vec<String>,
}

impl CheckedBuild {
    fn tested_packages(&self) -> BTreeSet<&str> {
        if !self.do_check || compiles_tests_only(&self.cargo_test_flags) {
            return BTreeSet::new();
        }
        packages_selected_by(&self.cargo_test_flags)
            .into_iter()
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestHostFacts {
    gpu_crates: Vec<String>,
    test_environment: Environment,
    validation_environment: Environment,
    checks: Vec<CheckedBuild>,
    dev_shell_environments: BTreeMap<String, Environment>,
    packaged_gpu_crates: Vec<String>,
    suite_environments: BTreeMap<String, Environment>,
    gpu_tests_host: String,
    gpu_host: String,
}

impl TestHostFacts {
    fn gpu_crates(&self) -> BTreeSet<&str> {
        self.gpu_crates.iter().map(String::as_str).collect()
    }
}

fn test_host_facts() -> Result<TestHostFacts, FixtureError> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("repository");
    copy_repository(&root)?;
    evaluate("gpu-tests.nix", &TreeArguments { root })
}

fn names_a_vulkan_driver(name: &str, value: &str) -> bool {
    value.contains(DRIVER_MANIFEST_DIRECTORY)
        || LOADER_DRIVER_VARIABLES
            .iter()
            .any(|variable| name == *variable || value.contains(variable))
}

fn entries_naming_a_vulkan_driver(environment: &Environment) -> Vec<&str> {
    environment
        .iter()
        .filter(|(name, value)| names_a_vulkan_driver(name, value))
        .map(|(name, _)| name.as_str())
        .collect()
}

#[test]
fn no_environment_of_tests_checks_shells_or_gpu_suites_names_a_vulkan_driver()
-> Result<(), FixtureError> {
    let facts = test_host_facts()?;
    let environments = [("test environment", &facts.test_environment)]
        .into_iter()
        .chain(
            facts
                .checks
                .iter()
                .map(|check| (check.drv_path.as_str(), &check.environment)),
        )
        .chain(
            facts
                .dev_shell_environments
                .iter()
                .chain(&facts.suite_environments)
                .map(|(name, environment)| (name.as_str(), environment)),
        );
    for (owner, environment) in environments {
        assert_eq!(
            entries_naming_a_vulkan_driver(environment),
            Vec::<&str>::new(),
            "{owner}"
        );
    }
    Ok(())
}

#[test]
fn every_gpu_suite_runs_with_the_validation_environment() -> Result<(), FixtureError> {
    let facts = test_host_facts()?;
    assert!(!facts.validation_environment.is_empty());
    for (crate_name, environment) in &facts.suite_environments {
        for (name, value) in &facts.validation_environment {
            assert_eq!(environment.get(name), Some(value), "{crate_name}: {name}");
        }
    }
    Ok(())
}

#[test]
fn every_check_hands_over_exactly_the_gpu_crates_it_tests() -> Result<(), FixtureError> {
    let facts = test_host_facts()?;
    let gpu_crates = facts.gpu_crates();
    for check in &facts.checks {
        let tested_on_gpu: BTreeSet<&str> = check
            .tested_packages()
            .intersection(&gpu_crates)
            .copied()
            .collect();
        let handed_over: BTreeSet<&str> =
            check.gpu_test_crates.iter().map(String::as_str).collect();
        assert_eq!(handed_over, tested_on_gpu, "{}", check.drv_path);
    }
    Ok(())
}

#[test]
fn the_gpu_tests_package_runs_each_gpu_crate_of_the_workspace_once() -> Result<(), FixtureError> {
    let facts = test_host_facts()?;
    let packaged: BTreeSet<&str> = facts
        .packaged_gpu_crates
        .iter()
        .map(String::as_str)
        .collect();
    assert!(!packaged.is_empty());
    assert_eq!(packaged.len(), facts.packaged_gpu_crates.len());
    assert_eq!(packaged, facts.gpu_crates());
    assert_eq!(
        facts
            .suite_environments
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        packaged
    );
    let handed_over: BTreeSet<&str> = facts
        .checks
        .iter()
        .flat_map(|check| check.gpu_test_crates.iter().map(String::as_str))
        .collect();
    assert_eq!(handed_over, packaged);
    Ok(())
}

#[test]
fn the_gpu_tests_app_runs_on_the_gpu_host() -> Result<(), FixtureError> {
    let facts = test_host_facts()?;
    assert_eq!(facts.gpu_tests_host, facts.gpu_host);
    Ok(())
}

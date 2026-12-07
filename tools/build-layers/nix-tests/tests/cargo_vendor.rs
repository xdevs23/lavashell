// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_cargo_model::lock::{CargoLock, LockedPackage};
use lavashell_command_output::json::{CommandError, successful_output};
use lavashell_command_output::nix::NixError;
use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::toml_files::write_toml;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";
const GIT: &str = "git+https://example.invalid/repo?rev=0123abc#0123abc";
const HASH: &str = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VendoredCommit {
    cargo_source: &'static str,
    hash: &'static str,
}

#[derive(Serialize)]
struct VendorArguments {
    lock: PathBuf,
    commits: Vec<VendoredCommit>,
}

fn locked(name: &str, source: &str) -> LockedPackage {
    LockedPackage {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        source: Some(source.to_owned().into()),
        checksum: (source == CRATES_IO).then(|| "0".repeat(64)),
        dependencies: Vec::new(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VendoredDerivations {
    vendor: PathBuf,
    supplied_cargo: PathBuf,
    package_set_cargo: PathBuf,
}

fn vendored_derivations(
    packages: &[(&str, &str)],
    commits: Vec<VendoredCommit>,
) -> Result<VendoredDerivations, FixtureError> {
    let directory = tempfile::tempdir()?;
    let lock = directory.path().join("Cargo.lock");
    let package = packages
        .iter()
        .map(|(name, source)| locked(name, source))
        .collect();
    write_toml(
        &lock,
        &CargoLock {
            version: 4,
            package,
        },
    )?;
    evaluate("cargo-vendor.nix", &VendorArguments { lock, commits })
}

fn requisites(derivation: &Path) -> Result<BTreeSet<PathBuf>, FixtureError> {
    let output = successful_output(
        Command::new("nix-store")
            .args(["--query", "--requisites"])
            .arg(derivation),
    )?;
    Ok(output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| PathBuf::from(OsStr::from_bytes(line)))
        .collect())
}

fn known_commit() -> Vec<VendoredCommit> {
    vec![VendoredCommit {
        cargo_source: GIT,
        hash: HASH,
    }]
}

#[test]
fn crates_from_crates_io_and_a_known_commit_are_vendored() -> Result<(), FixtureError> {
    let derivations = vendored_derivations(
        &[("registry-crate", CRATES_IO), ("git-crate", GIT)],
        known_commit(),
    )?;
    assert_eq!(derivations.vendor.extension(), Some(OsStr::new("drv")));
    Ok(())
}

#[test]
fn a_lock_without_git_crates_needs_no_commits() -> Result<(), FixtureError> {
    let derivations = vendored_derivations(&[("registry-crate", CRATES_IO)], Vec::new())?;
    assert_eq!(derivations.vendor.extension(), Some(OsStr::new("drv")));
    Ok(())
}

#[test]
fn git_crates_are_unpacked_with_the_cargo_of_the_supplied_platform() -> Result<(), FixtureError> {
    let derivations = vendored_derivations(&[("git-crate", GIT)], known_commit())?;
    assert_ne!(derivations.supplied_cargo, derivations.package_set_cargo);
    let requisites = requisites(&derivations.vendor)?;
    assert!(requisites.contains(&derivations.supplied_cargo));
    assert!(!requisites.contains(&derivations.package_set_cargo));
    Ok(())
}

#[test]
fn a_commit_without_a_hash_fails_evaluation_naming_the_crate() {
    let failure = vendored_derivations(&[("git-crate", GIT)], Vec::new());
    assert!(matches!(
        failure,
        Err(FixtureError::Nix(NixError::Command(CommandError::Failed { stderr, .. })))
            if stderr.contains("git-crate")
    ));
}

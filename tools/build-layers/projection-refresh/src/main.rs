// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod activations;
mod cargo;
mod concurrency;
mod error;
mod files;
mod projection_start;
mod refresh;
mod seed;
mod stage;

use crate::cargo::Cargo;
use crate::error::Error;
use crate::files::read_json;
use crate::refresh::{PackageEntry, Toolkit, package_name, refresh_projections};
use crate::seed::Seeds;
use crate::stage::publish_staged_refresh;
use clap::Parser;
use lavashell_cargo_model::contract::ProjectionContract;
use lavashell_command_output::nix::NixEvaluator;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const CONTRACT: &str = "nix/projection-contract.json";
const PACKAGE_DIRECTORIES: &str = "nix/refresh-package-directories.nix";

#[derive(Parser)]
struct Arguments {
    #[arg(long = "package")]
    packages: Vec<String>,
}

fn main() -> ExitCode {
    match run(&Arguments::parse().packages) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error} {}", error.next_step());
            ExitCode::FAILURE
        }
    }
}

#[derive(Serialize)]
struct PackageDirectoryArguments<'arguments> {
    root: &'arguments Path,
}

fn package_directories(nix: &NixEvaluator, root: &Path) -> Result<Vec<String>, Error> {
    Ok(nix.evaluate(
        &root.join(PACKAGE_DIRECTORIES),
        &PackageDirectoryArguments { root },
    )?)
}

fn package_entries(
    nix: &NixEvaluator,
    root: &Path,
    contract: &ProjectionContract,
    selected: &[String],
) -> Result<Vec<PackageEntry>, Error> {
    let entries = package_directories(nix, root)?
        .into_iter()
        .map(|directory| {
            package_name(&root.join(&directory)).map(|package| PackageEntry { directory, package })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if selected.is_empty() {
        return Ok(entries);
    }
    let native = package_name(&root.join(&contract.native_directory))?;
    let unknown: Vec<String> = selected
        .iter()
        .filter(|name| **name != native && !entries.iter().any(|entry| entry.package == **name))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(Error::UnknownPackages { packages: unknown });
    }
    Ok(entries
        .into_iter()
        .filter(|entry| selected.contains(&entry.package))
        .collect())
}

fn run(packages: &[String]) -> Result<(), Error> {
    let root = std::env::current_dir().map_err(|source| Error::ReadFile {
        path: PathBuf::from("."),
        source,
    })?;
    if !root.join(CONTRACT).is_file() {
        return Err(Error::NotRepositoryRoot { directory: root });
    }
    let contract: ProjectionContract = read_json(&root.join(CONTRACT))?;
    let nix = NixEvaluator::from_environment()?;
    let entries = package_entries(&nix, &root, &contract, packages)?;
    let cargo = Cargo {
        target: contract.target.clone(),
        profile: contract.profile.clone(),
    };
    let refreshed = publish_staged_refresh(&root.join(&contract.projection_directory), |staged| {
        let toolkit = Toolkit {
            cargo: &cargo,
            seeds: Seeds {
                nix: &nix,
                root: &root,
                projections: staged,
                contract: &contract,
            },
            contract: &contract,
            root: &root,
        };
        refresh_projections(&toolkit, &entries)
    })?;
    for refreshed in refreshed {
        if let Some(unresolved) = refreshed.unresolved_stored_crate {
            println!(
                "{}: the stored projection lists {} {}, which Cargo.lock no longer resolves, so the refresh started from Cargo.lock",
                refreshed.package, unresolved.name, unresolved.version
            );
        }
        if let Some(units) = refreshed.external_units {
            println!("{}: {units} matching external units", refreshed.package);
        }
    }
    println!("Projection locks refreshed; no compilation performed");
    Ok(())
}

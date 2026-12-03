// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/cargo/commands/cargo-metadata.html#json-format
// https://doc.rust-lang.org/cargo/reference/environment-variables.html#environment-variables-cargo-reads
use crate::error::Error;
use lavashell_package_metadata::{CrateRole, PackageMetadata};
use lavashell_reachability_analysis::Run;
use lavashell_reachability_facts::{
    Collection, FACTS_EXTENSION, PackageFeatures, read_crate_facts,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const COLLECTION_FILE: &str = "collection.json";
const CRATES_DIRECTORY: &str = "crates";
const TARGET_DIRECTORY: &str = "reachability";
const WRAPPER_VARIABLE: &str = "RUSTC_WORKSPACE_WRAPPER";
const CARGO: &str = "cargo";
const PACKAGE_OPTION: &str = "--package";
const TARGET_OPTION: &str = "--target";
const TARGET_DIRECTORY_OPTION: &str = "--target-dir";
const NO_DEFAULT_FEATURES_OPTION: &str = "--no-default-features";

#[derive(Clone, Copy)]
pub enum DefaultFeatures {
    Enabled,
    Disabled,
}

impl DefaultFeatures {
    fn cargo_options(self) -> &'static [&'static str] {
        match self {
            Self::Enabled => &[],
            Self::Disabled => &[NO_DEFAULT_FEATURES_OPTION],
        }
    }
}

pub struct CollectRun<'run> {
    pub run_directory: &'run Path,
    pub target: Option<&'run str>,
    pub selected: &'run [String],
    pub default_features: DefaultFeatures,
    pub source_root: Option<&'run Path>,
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_root: PathBuf,
    target_directory: PathBuf,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    targets: Vec<Target>,
    features: BTreeMap<String, Vec<String>>,
    metadata: Option<PackageMetadata>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
}

impl Target {
    fn crate_name(&self) -> String {
        self.name.replace('-', "_")
    }
}

impl Package {
    fn role(&self) -> Option<CrateRole> {
        self.metadata.as_ref().and_then(PackageMetadata::role)
    }
}

fn run_cargo(
    subcommand: &'static str,
    arguments: &[&OsStr],
    environment: &[(&str, &OsStr)],
) -> Result<(), Error> {
    let status = Command::new(CARGO)
        .arg(subcommand)
        .args(arguments)
        .envs(environment.iter().copied())
        .status()
        .map_err(|source| Error::StartCargo { subcommand, source })?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Cargo { subcommand, status })
    }
}

fn read_metadata() -> Result<Metadata, Error> {
    let subcommand = "metadata";
    let output = Command::new(CARGO)
        .args([
            subcommand,
            "--no-deps",
            "--offline",
            "--locked",
            "--format-version",
            "1",
        ])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| Error::StartCargo { subcommand, source })?;
    if !output.status.success() {
        return Err(Error::Cargo {
            subcommand,
            status: output.status,
        });
    }
    serde_json::from_slice(&output.stdout).map_err(Error::ReadMetadata)
}

fn prepare_directory(directory: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(directory).map_err(|source| Error::CreateDirectory {
        path: directory.to_owned(),
        source,
    })?;
    let listed = |source| Error::ClearFacts {
        path: directory.to_owned(),
        source,
    };
    for entry in std::fs::read_dir(directory).map_err(listed)? {
        let path = entry.map_err(listed)?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == FACTS_EXTENSION)
        {
            std::fs::remove_file(&path).map_err(|source| Error::ClearFacts { path, source })?;
        }
    }
    Ok(())
}

fn write_collection(path: &Path, collection: &Collection) -> Result<(), Error> {
    let file = File::create(path).map_err(|source| Error::CreateCollection {
        path: path.to_owned(),
        source,
    })?;
    serde_json::to_writer(BufWriter::new(file), collection).map_err(|source| {
        Error::WriteCollection {
            path: path.to_owned(),
            source,
        }
    })
}

pub(crate) fn read_collection(path: &Path) -> Result<Collection, Error> {
    let file = File::open(path).map_err(|source| Error::OpenCollection {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_reader(BufReader::new(file)).map_err(|source| Error::ReadCollection {
        path: path.to_owned(),
        source,
    })
}

struct Roots {
    metadata_workspace: PathBuf,
    workspace: PathBuf,
    workspace_in_source: PathBuf,
    source: PathBuf,
}

impl Roots {
    fn manifest(&self, package: &Package) -> Result<PathBuf, Error> {
        let member = (package.manifest_path)
            .strip_prefix(&self.metadata_workspace)
            .map_err(|_outside_the_workspace| Error::ManifestOutsideWorkspace {
                manifest: package.manifest_path.clone(),
                workspace_root: self.metadata_workspace.clone(),
            })?;
        Ok(self.workspace_in_source.join(member))
    }
}

fn declared_features(
    metadata: &Metadata,
    roots: &Roots,
    test_packages: &BTreeSet<String>,
) -> Result<Vec<PackageFeatures>, Error> {
    (metadata.packages.iter())
        .filter(|package| !test_packages.contains(&package.name))
        .map(|package| {
            Ok(PackageFeatures {
                package: package.name.clone(),
                manifest: roots.manifest(package)?,
                features: package.features.keys().cloned().collect(),
            })
        })
        .collect()
}

fn checked_packages<'metadata>(
    metadata: &'metadata Metadata,
    test_packages: &BTreeSet<String>,
    selected: &'metadata [String],
) -> Result<Vec<&'metadata str>, Error> {
    if selected.is_empty() {
        return Ok((metadata.packages.iter())
            .map(|package| package.name.as_str())
            .filter(|name| !test_packages.contains(*name))
            .collect());
    }
    for name in selected {
        if test_packages.contains(name) {
            return Err(Error::TestPackage { name: name.clone() });
        }
        if !metadata
            .packages
            .iter()
            .any(|package| package.name == *name)
        {
            return Err(Error::UnknownPackage { name: name.clone() });
        }
    }
    Ok(selected.iter().map(String::as_str).collect())
}

fn package_options<'name>(names: impl IntoIterator<Item = &'name str>) -> Vec<&'name OsStr> {
    (names.into_iter())
        .flat_map(|name| [OsStr::new(PACKAGE_OPTION), OsStr::new(name)])
        .collect()
}

fn roots(metadata: &Metadata, source_root: Option<&Path>) -> Result<Roots, Error> {
    let workspace_root = std::fs::canonicalize(&metadata.workspace_root).map_err(|source| {
        Error::ResolveWorkspaceRoot {
            path: metadata.workspace_root.clone(),
            source,
        }
    })?;
    let source_root = match source_root {
        Some(path) => std::fs::canonicalize(path).map_err(|source| Error::ResolveSourceRoot {
            path: path.to_owned(),
            source,
        })?,
        None => workspace_root.clone(),
    };
    match workspace_root.strip_prefix(&source_root) {
        Ok(workspace_in_source) => Ok(Roots {
            metadata_workspace: metadata.workspace_root.clone(),
            workspace_in_source: workspace_in_source.to_owned(),
            workspace: workspace_root,
            source: source_root,
        }),
        Err(_outside_the_source_root) => Err(Error::WorkspaceOutsideSourceRoot {
            workspace_root,
            source_root,
        }),
    }
}

pub fn collect(run: &CollectRun<'_>) -> Result<(), Error> {
    let CollectRun {
        run_directory,
        target,
        selected,
        default_features,
        source_root,
    } = *run;
    let run_directory =
        std::path::absolute(run_directory).map_err(|source| Error::ResolveRunDirectory {
            path: run_directory.to_owned(),
            source,
        })?;
    let metadata = read_metadata()?;
    let roots = roots(&metadata, source_root)?;
    let with_role = |role| -> BTreeSet<String> {
        (metadata.packages.iter())
            .filter(|package| package.role() == Some(role))
            .map(|package| package.name.clone())
            .collect()
    };
    let test_packages = with_role(CrateRole::Test);
    let checked = checked_packages(&metadata, &test_packages, selected)?;
    let declared_features = declared_features(&metadata, &roots, &test_packages)?;
    let crates_directory = run_directory.join(CRATES_DIRECTORY);
    prepare_directory(&crates_directory)?;
    let collection_path = run_directory.join(COLLECTION_FILE);
    write_collection(
        &collection_path,
        &Collection {
            facts_directory: crates_directory.clone(),
            workspace_root: roots.workspace,
            source_root: roots.source,
            workspace_crates: (metadata.packages.iter())
                .flat_map(|package| &package.targets)
                .map(Target::crate_name)
                .collect(),
            public_libraries: with_role(CrateRole::PublicLibrary),
            test_packages,
            declared_features,
        },
    )?;
    let target_directory = metadata.target_directory.join(TARGET_DIRECTORY);
    let target_options: Vec<&OsStr> = (target.into_iter())
        .flat_map(|target| [OsStr::new(TARGET_OPTION), OsStr::new(target)])
        .collect();
    let mut clean = vec![
        OsStr::new("--offline"),
        OsStr::new("--locked"),
        OsStr::new(TARGET_DIRECTORY_OPTION),
        target_directory.as_os_str(),
    ];
    clean.extend(&target_options);
    clean.extend(package_options(
        (metadata.packages.iter()).map(|package| package.name.as_str()),
    ));
    run_cargo("clean", &clean, &[])?;
    let mut check = vec![
        OsStr::new("--offline"),
        OsStr::new("--locked"),
        OsStr::new("--lib"),
        OsStr::new("--bins"),
        OsStr::new(TARGET_DIRECTORY_OPTION),
        target_directory.as_os_str(),
    ];
    check.extend(&target_options);
    check.extend(default_features.cargo_options().iter().map(OsStr::new));
    check.extend(package_options(checked.iter().copied()));
    let executable = std::env::current_exe().map_err(Error::CurrentExecutable)?;
    run_cargo(
        "check",
        &check,
        &[
            (WRAPPER_VARIABLE, executable.as_os_str()),
            (Collection::VARIABLE, collection_path.as_os_str()),
        ],
    )?;
    let recorded: BTreeSet<String> = (read_crate_facts(&crates_directory)?.into_iter())
        .map(|facts| facts.package)
        .collect();
    let packages: Vec<String> = (checked.into_iter())
        .filter(|name| !recorded.contains(*name))
        .map(str::to_owned)
        .collect();
    if packages.is_empty() {
        Ok(())
    } else {
        Err(Error::FactsMissing {
            variable: WRAPPER_VARIABLE,
            packages,
        })
    }
}

pub fn read_run(run_directory: &Path) -> Result<Run, Error> {
    Ok(Run {
        crates: read_crate_facts(&run_directory.join(CRATES_DIRECTORY))?,
        declared_features: read_collection(&run_directory.join(COLLECTION_FILE))?.declared_features,
    })
}

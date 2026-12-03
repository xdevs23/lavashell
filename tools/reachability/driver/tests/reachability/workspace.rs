// SPDX-License-Identifier: GPL-3.0-only
use lavashell_package_metadata::CrateRole;
use serde::Serialize;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use tempfile::TempDir;

const REACHABILITY: &str = env!("CARGO_BIN_EXE_lavashell-reachability");
const TARGET_DIRECTORY_VARIABLE: &str = "CARGO_TARGET_DIR";
const COLLECTION_VARIABLE: &str = "LAVASHELL_REACHABILITY_COLLECTION";
const MANIFEST_FILE: &str = "Cargo.toml";
const BUILD_SCRIPT_FILE: &str = "build.rs";
const EXECUTABLE_MODE: u32 = 0o755;
pub const WORKSPACE_DIRECTORY: &str = "workspace";

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("the test cannot create the synthetic workspace")]
    Write(#[source] std::io::Error),
    #[error("the test cannot write a manifest of the synthetic workspace")]
    Manifest(#[source] toml::ser::Error),
    #[error(
        "the synthetic crate {name} depends on {dependency}, which the scenario does not define"
    )]
    UnknownDependency {
        name: &'static str,
        dependency: &'static str,
    },
    #[error("cargo generate-lockfile cannot run in the synthetic workspace")]
    StartLock(#[source] std::io::Error),
    #[error("cargo generate-lockfile exited with {status} in the synthetic workspace")]
    Lock { status: ExitStatus },
    #[error("the test cannot run the reachability check")]
    Run(#[source] std::io::Error),
    #[error("collecting the facts of the synthetic workspace exited with {status}: {errors}")]
    Collect { status: ExitStatus, errors: String },
    #[error("the report is not UTF-8")]
    Report(#[source] std::string::FromUtf8Error),
    #[error("the source of {name} holds no line with {line} that holds {item}")]
    MissingNeedle {
        name: &'static str,
        line: &'static str,
        item: &'static str,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    code: Option<i32>,
    lines: Vec<String>,
}

impl Report {
    pub fn findings(lines: Vec<String>) -> Self {
        Self {
            code: Some(1),
            lines,
        }
    }

    pub fn clean() -> Self {
        Self {
            code: Some(0),
            lines: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    WorkspaceMember,
    OutsideWorkspace,
}

impl Placement {
    const fn directory(self) -> &'static str {
        match self {
            Self::WorkspaceMember => WORKSPACE_DIRECTORY,
            Self::OutsideWorkspace => "foreign",
        }
    }
}

#[derive(Clone, Copy)]
enum CrateTarget {
    Library,
    ProcMacro,
    Binary,
}

impl CrateTarget {
    const fn root_file(self) -> &'static str {
        match self {
            Self::Library | Self::ProcMacro => "lib.rs",
            Self::Binary => "main.rs",
        }
    }

    const fn library_table(self) -> Option<LibraryTable> {
        match self {
            Self::ProcMacro => Some(LibraryTable { proc_macro: true }),
            Self::Library | Self::Binary => None,
        }
    }
}

pub struct ConditionalDependency {
    pub condition: &'static str,
    pub name: &'static str,
    pub features: &'static [&'static str],
}

pub struct Crate {
    name: &'static str,
    placement: Placement,
    target: CrateTarget,
    role: Option<CrateRole>,
    dependencies: &'static [&'static str],
    conditional_dependencies: &'static [ConditionalDependency],
    features: &'static [(&'static str, &'static [&'static str])],
    source: &'static str,
    build_script: Option<&'static str>,
}

impl Crate {
    const fn member(
        name: &'static str,
        target: CrateTarget,
        role: Option<CrateRole>,
        dependencies: &'static [&'static str],
        source: &'static str,
    ) -> Self {
        Self {
            name,
            placement: Placement::WorkspaceMember,
            target,
            role,
            dependencies,
            conditional_dependencies: &[],
            features: &[],
            source,
            build_script: None,
        }
    }

    const fn outside_workspace(
        name: &'static str,
        target: CrateTarget,
        source: &'static str,
    ) -> Self {
        Self {
            name,
            placement: Placement::OutsideWorkspace,
            target,
            role: None,
            dependencies: &[],
            conditional_dependencies: &[],
            features: &[],
            source,
            build_script: None,
        }
    }

    pub const fn public_library(
        name: &'static str,
        dependencies: &'static [&'static str],
        source: &'static str,
    ) -> Self {
        Self::member(
            name,
            CrateTarget::Library,
            Some(CrateRole::PublicLibrary),
            dependencies,
            source,
        )
    }

    pub const fn library(
        name: &'static str,
        dependencies: &'static [&'static str],
        source: &'static str,
    ) -> Self {
        Self::member(name, CrateTarget::Library, None, dependencies, source)
    }

    pub const fn test_library(
        name: &'static str,
        dependencies: &'static [&'static str],
        source: &'static str,
    ) -> Self {
        Self::member(
            name,
            CrateTarget::Library,
            Some(CrateRole::Test),
            dependencies,
            source,
        )
    }

    pub const fn binary(
        name: &'static str,
        dependencies: &'static [&'static str],
        source: &'static str,
    ) -> Self {
        Self::member(name, CrateTarget::Binary, None, dependencies, source)
    }

    pub const fn foreign_library(name: &'static str, source: &'static str) -> Self {
        Self::outside_workspace(name, CrateTarget::Library, source)
    }

    pub const fn foreign_proc_macro(name: &'static str, source: &'static str) -> Self {
        Self::outside_workspace(name, CrateTarget::ProcMacro, source)
    }

    pub const fn with_build_script(self, build_script: &'static str) -> Self {
        Self {
            build_script: Some(build_script),
            ..self
        }
    }

    pub const fn with_features(
        self,
        features: &'static [(&'static str, &'static [&'static str])],
    ) -> Self {
        Self { features, ..self }
    }

    pub const fn with_conditional_dependencies(
        self,
        conditional_dependencies: &'static [ConditionalDependency],
    ) -> Self {
        Self {
            conditional_dependencies,
            ..self
        }
    }

    pub fn at(&self, line: &'static str, item: &'static str) -> Result<String, Failure> {
        (self.source.lines().enumerate())
            .filter(|(_, text)| text.contains(line))
            .find_map(|(index, text)| {
                let column = text.find(item)?;
                Some(format!(
                    "{}/src/{}:{}:{}",
                    self.name,
                    self.target.root_file(),
                    index + 1,
                    column + 1
                ))
            })
            .ok_or(Failure::MissingNeedle {
                name: self.name,
                line,
                item,
            })
    }

    fn dependency(
        &self,
        scenario: &Path,
        crates: &[Crate],
        dependency: &'static str,
        features: &'static [&'static str],
    ) -> Result<(&'static str, PathDependency), Failure> {
        let path = (crates.iter())
            .find(|candidate| candidate.name == dependency)
            .map(|candidate| candidate.directory(scenario))
            .ok_or(Failure::UnknownDependency {
                name: self.name,
                dependency,
            })?;
        Ok((dependency, PathDependency { path, features }))
    }

    fn manifest(&self, scenario: &Path, crates: &[Crate]) -> Result<CrateManifest, Failure> {
        let dependencies = (self.dependencies.iter())
            .map(|dependency| self.dependency(scenario, crates, dependency, &[]))
            .collect::<Result<_, Failure>>()?;
        let mut target: BTreeMap<&'static str, TargetTable> = BTreeMap::new();
        for conditional in self.conditional_dependencies {
            let (name, dependency) =
                self.dependency(scenario, crates, conditional.name, conditional.features)?;
            let _replaced = (target.entry(conditional.condition).or_default())
                .dependencies
                .insert(name, dependency);
        }
        Ok(CrateManifest {
            package: PackageTable {
                name: self.name,
                version: "0.1.0",
                edition: "2024",
                metadata: (self.role).map(|role| PackageMetadataTable {
                    lavashell: RoleTable {
                        role: manifest_spelling(role),
                    },
                }),
            },
            lib: self.target.library_table(),
            features: self.features.iter().copied().collect(),
            dependencies,
            target,
        })
    }

    fn directory(&self, scenario: &Path) -> PathBuf {
        scenario.join(self.placement.directory()).join(self.name)
    }

    fn write(&self, scenario: &Path, crates: &[Crate]) -> Result<(), Failure> {
        let directory = self.directory(scenario);
        write_manifest(
            &directory.join(MANIFEST_FILE),
            &self.manifest(scenario, crates)?,
        )?;
        write(
            &directory.join("src").join(self.target.root_file()),
            self.source,
        )?;
        match self.build_script {
            Some(build_script) => write(&directory.join(BUILD_SCRIPT_FILE), build_script),
            None => Ok(()),
        }
    }
}

#[derive(Serialize)]
struct WorkspaceManifest {
    workspace: WorkspaceTable,
}

#[derive(Serialize)]
struct WorkspaceTable {
    members: Vec<&'static str>,
    resolver: &'static str,
}

#[derive(Serialize)]
struct CrateManifest {
    package: PackageTable,
    #[serde(skip_serializing_if = "Option::is_none")]
    lib: Option<LibraryTable>,
    features: BTreeMap<&'static str, &'static [&'static str]>,
    dependencies: BTreeMap<&'static str, PathDependency>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    target: BTreeMap<&'static str, TargetTable>,
}

#[derive(Default, Serialize)]
struct TargetTable {
    dependencies: BTreeMap<&'static str, PathDependency>,
}

#[derive(Serialize)]
struct PackageTable {
    name: &'static str,
    version: &'static str,
    edition: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<PackageMetadataTable>,
}

#[derive(Serialize)]
struct LibraryTable {
    #[serde(rename = "proc-macro")]
    proc_macro: bool,
}

#[derive(Serialize)]
struct PackageMetadataTable {
    lavashell: RoleTable,
}

#[derive(Serialize)]
struct RoleTable {
    role: &'static str,
}

const fn manifest_spelling(role: CrateRole) -> &'static str {
    match role {
        CrateRole::Test => "test",
        CrateRole::PublicLibrary => "public-library",
    }
}

#[derive(Serialize)]
struct PathDependency {
    path: PathBuf,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    features: &'static [&'static str],
}

fn write(path: &Path, content: &str) -> Result<(), Failure> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Failure::Write)?;
    }
    std::fs::write(path, content).map_err(Failure::Write)
}

fn write_manifest(path: &Path, manifest: &impl Serialize) -> Result<(), Failure> {
    write(path, &toml::to_string(manifest).map_err(Failure::Manifest)?)
}

pub struct Scenario {
    directory: TempDir,
}

impl Scenario {
    pub fn create(crates: &[Crate]) -> Result<Self, Failure> {
        let directory = TempDir::new().map_err(Failure::Write)?;
        let scenario = Self { directory };
        write_manifest(
            &scenario.workspace().join(MANIFEST_FILE),
            &WorkspaceManifest {
                workspace: WorkspaceTable {
                    members: (crates.iter())
                        .filter(|member| member.placement == Placement::WorkspaceMember)
                        .map(|member| member.name)
                        .collect(),
                    resolver: "3",
                },
            },
        )?;
        for written in crates {
            written.write(scenario.directory.path(), crates)?;
        }
        let locked = Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(scenario.workspace())
            .env_remove(TARGET_DIRECTORY_VARIABLE)
            .status()
            .map_err(Failure::StartLock)?;
        if !locked.success() {
            return Err(Failure::Lock { status: locked });
        }
        Ok(scenario)
    }

    fn workspace(&self) -> PathBuf {
        (self.directory.path()).join(Placement::WorkspaceMember.directory())
    }

    fn run(
        &self,
        arguments: &[&OsStr],
        target_directory: &Path,
        environment: &[(&str, &OsStr)],
    ) -> Result<Output, Failure> {
        Command::new(REACHABILITY)
            .args(arguments)
            .current_dir(self.workspace())
            .env(TARGET_DIRECTORY_VARIABLE, target_directory)
            .env_remove(COLLECTION_VARIABLE)
            .envs(environment.iter().copied())
            .output()
            .map_err(Failure::Run)
    }

    pub fn write_script(&self, name: &str, content: &str) -> Result<PathBuf, Failure> {
        let path = self.directory.path().join(name);
        write(&path, content)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(EXECUTABLE_MODE))
            .map_err(Failure::Write)?;
        Ok(path)
    }

    pub fn collect(&self, run_label: &str) -> Result<PathBuf, Failure> {
        self.collect_with(run_label, &[])
    }

    pub fn root(&self) -> &Path {
        self.directory.path()
    }

    pub fn collect_with(
        &self,
        run_label: &str,
        environment: &[(&str, &OsStr)],
    ) -> Result<PathBuf, Failure> {
        self.collect_run(run_label, &[], environment)
    }

    pub fn collect_with_arguments(
        &self,
        run_label: &str,
        arguments: &[&OsStr],
    ) -> Result<PathBuf, Failure> {
        self.collect_run(run_label, arguments, &[])
    }

    fn collect_run(
        &self,
        run_label: &str,
        arguments: &[&OsStr],
        environment: &[(&str, &OsStr)],
    ) -> Result<PathBuf, Failure> {
        let facts = self.directory.path().join("facts").join(run_label);
        let target_directory = self.directory.path().join("target").join(run_label);
        let mut collect = vec![
            OsStr::new("collect"),
            OsStr::new("--facts"),
            facts.as_os_str(),
        ];
        collect.extend(arguments);
        let collected = self.run(&collect, &target_directory, environment)?;
        if !collected.status.success() {
            return Err(Failure::Collect {
                status: collected.status,
                errors: String::from_utf8_lossy(&collected.stderr).into_owned(),
            });
        }
        Ok(facts)
    }

    pub fn report(&self, runs: &[PathBuf]) -> Result<Report, Failure> {
        let arguments: Vec<&OsStr> = std::iter::once(OsStr::new("report"))
            .chain(runs.iter().map(|run| run.as_os_str()))
            .collect();
        let reported = self.run(&arguments, &self.directory.path().join("target"), &[])?;
        Ok(Report {
            code: reported.status.code(),
            lines: String::from_utf8(reported.stdout)
                .map_err(Failure::Report)?
                .lines()
                .map(str::to_owned)
                .collect(),
        })
    }
}

pub fn report_of(crates: &[Crate]) -> Result<Report, Failure> {
    let scenario = Scenario::create(crates)?;
    let facts = scenario.collect("only")?;
    scenario.report(&[facts])
}

pub fn unreachable(at: &str, name: &str) -> String {
    format!(
        "{at}: no entry point of non-test code reaches {name}. Call it from non-test code or remove it"
    )
}

pub fn unconstructed(at: &str, name: &str) -> String {
    format!(
        "{at}: no non-test code constructs {name}. Construct it in non-test code, or remove the variant and the code that handles it"
    )
}

pub fn uncompiled(manifest: &str, feature: &str, package: &str) -> String {
    format!(
        "{manifest}: no non-test build compiles the feature {feature} of {package}. Enable it from non-test code or remove it"
    )
}

pub fn handling(at: &str, name: &str) -> String {
    format!(
        "{at}: this code handles {name}, which no non-test code constructs. Remove it together with the variant"
    )
}

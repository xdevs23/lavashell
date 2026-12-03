// SPDX-License-Identifier: GPL-3.0-only
use lavashell_reachability_facts::FactsError;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::string::FromUtf8Error;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cargo {subcommand} cannot be started")]
    StartCargo {
        subcommand: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("cargo {subcommand} exited with {status}")]
    Cargo {
        subcommand: &'static str,
        status: ExitStatus,
    },
    #[error("the output of cargo metadata cannot be read")]
    ReadMetadata(#[source] serde_json::Error),
    #[error("the package {name} is not a member of the workspace")]
    UnknownPackage { name: String },
    #[error("the package {name} is a test crate, whose code the check leaves out")]
    TestPackage { name: String },
    #[error("the facts directory {path} cannot be resolved to an absolute path")]
    ResolveRunDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the source root {path} cannot be resolved to an existing directory")]
    ResolveSourceRoot {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the workspace root {path} cannot be resolved to an existing directory")]
    ResolveWorkspaceRoot {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the workspace root {workspace_root} lies outside the source root {source_root}")]
    WorkspaceOutsideSourceRoot {
        workspace_root: PathBuf,
        source_root: PathBuf,
    },
    #[error("the manifest {manifest} lies outside the workspace root {workspace_root}")]
    ManifestOutsideWorkspace {
        manifest: PathBuf,
        workspace_root: PathBuf,
    },
    #[error("the directory {path} cannot be created")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the facts of an earlier collection in {path} cannot be removed")]
    ClearFacts {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the collection settings {path} cannot be created")]
    CreateCollection {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the collection settings {path} cannot be written")]
    WriteCollection {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("the collection settings {path} cannot be opened")]
    OpenCollection {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the collection settings {path} cannot be read")]
    ReadCollection {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "cargo checked {} without running the program named in {variable}, so the facts of these packages are missing",
        packages.join(", ")
    )]
    FactsMissing {
        variable: &'static str,
        packages: Vec<String>,
    },
    #[error("the path of the running program cannot be found")]
    CurrentExecutable(#[source] std::io::Error),
    #[error("cargo started the wrapper without the path of rustc")]
    MissingCompiler,
    #[error("the argument {argument} is not UTF-8")]
    ArgumentNotUtf8 { argument: String },
    #[error("cargo set the package name {name} in {variable}, which is not UTF-8")]
    PackageNameNotUtf8 {
        variable: &'static str,
        name: String,
    },
    #[error("rustc cannot be started")]
    StartCompiler(#[source] std::io::Error),
    #[error("rustc --print sysroot exited with {status}")]
    Sysroot { status: ExitStatus },
    #[error("rustc --print sysroot printed a path that is not UTF-8")]
    SysrootNotUtf8(#[source] FromUtf8Error),
    #[error("the facts of a crate cannot be stored or loaded")]
    Facts(#[from] FactsError),
}

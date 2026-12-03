// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use std::fmt;

pub enum NextStep {
    EnterDevelopmentShell,
    FixCargoWorkspace,
    NameNonTestPackage,
    NameSourceRoot,
    MoveMemberIntoWorkspace,
    LeaveWorkspaceWrapperFree,
    FixFileSystem,
    ReportDefect,
}

impl fmt::Display for NextStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::EnterDevelopmentShell => {
                "Run the reachability check inside the development shell, which provides cargo and rustc."
            }
            Self::FixCargoWorkspace => concat!(
                "Fix the build of the workspace that cargo reported above, ",
                "then run the reachability check again.",
            ),
            Self::NameNonTestPackage => {
                "Name a member of the workspace whose manifest does not mark it as a test crate."
            }
            Self::NameSourceRoot => {
                "Name a source root that exists and contains the root of the checked workspace."
            }
            Self::MoveMemberIntoWorkspace => concat!(
                "Move the package named above into the directory of the workspace root, ",
                "then run the reachability check again.",
            ),
            Self::LeaveWorkspaceWrapperFree => concat!(
                "Stop the tool that sets the workspace wrapper of cargo, such as cargo-auditable, ",
                "so the reachability check runs its own, then run the reachability check again.",
            ),
            Self::FixFileSystem => concat!(
                "Make the path named above writable or remove what blocks it, ",
                "then run the reachability check again.",
            ),
            Self::ReportDefect => concat!(
                "The reachability check is defective. ",
                "Report this output to the developers of the project.",
            ),
        })
    }
}

pub fn next_step(error: &Error) -> NextStep {
    match error {
        Error::StartCargo { .. } | Error::StartCompiler(_) => NextStep::EnterDevelopmentShell,
        Error::Cargo { .. } | Error::Sysroot { .. } => NextStep::FixCargoWorkspace,
        Error::ManifestOutsideWorkspace { .. } => NextStep::MoveMemberIntoWorkspace,
        Error::UnknownPackage { .. } | Error::TestPackage { .. } => NextStep::NameNonTestPackage,
        Error::ResolveSourceRoot { .. } | Error::WorkspaceOutsideSourceRoot { .. } => {
            NextStep::NameSourceRoot
        }
        Error::FactsMissing { .. } => NextStep::LeaveWorkspaceWrapperFree,
        Error::ResolveRunDirectory { .. }
        | Error::ResolveWorkspaceRoot { .. }
        | Error::CreateDirectory { .. }
        | Error::ClearFacts { .. }
        | Error::CreateCollection { .. }
        | Error::OpenCollection { .. }
        | Error::Facts(_) => NextStep::FixFileSystem,
        Error::ReadMetadata(_)
        | Error::WriteCollection { .. }
        | Error::ReadCollection { .. }
        | Error::CurrentExecutable(_)
        | Error::MissingCompiler
        | Error::ArgumentNotUtf8 { .. }
        | Error::PackageNameNotUtf8 { .. }
        | Error::SysrootNotUtf8(_) => NextStep::ReportDefect,
    }
}

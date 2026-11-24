// SPDX-License-Identifier: GPL-3.0-only
use lavashell_plan_check::stub_layer_reuse::{RecompileCause, StubLayerRecordError};
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path} cannot be opened: {source}")]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} cannot be read: {source}")]
    ReadLine {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("line {line} of {path} is not a cargo message: {source}")]
    RecordLine {
        path: PathBuf,
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error(transparent)]
    StubLayerRecord(#[from] StubLayerRecordError),
}

pub enum NextStep {
    PlanUnitInStubLayer,
    BuildOnStubLayerResolvingLikePackage,
    ComparePlatformAndDependencies,
    BuildLikeStubLayer,
    ReportDefect,
}

impl Error {
    pub fn next_step(&self) -> NextStep {
        match self {
            Self::Open { .. }
            | Self::ReadLine { .. }
            | Self::RecordLine { .. }
            | Self::StubLayerRecord(_) => NextStep::ReportDefect,
        }
    }
}

impl From<&RecompileCause<'_>> for NextStep {
    fn from(cause: &RecompileCause<'_>) -> Self {
        match cause {
            RecompileCause::UnplannedTarget
            | RecompileCause::UnplannedProfile { .. }
            | RecompileCause::OtherFeatures { .. } => Self::PlanUnitInStubLayer,
            RecompileCause::OtherHash { .. } => Self::ComparePlatformAndDependencies,
            RecompileCause::PlannedUnitRebuilt => Self::BuildLikeStubLayer,
        }
    }
}

impl fmt::Display for NextStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlanUnitInStubLayer => formatter.write_str(
                "Extend the projection refresh in tools/build-layers so that the stub layer plans this unit. \
                 Run `nix run .#refresh-cargo-projections` and commit the refreshed projections.",
            ),
            Self::BuildOnStubLayerResolvingLikePackage => formatter.write_str(
                "This package does not share the dependency resolution of the stub layer. \
                 Build it above a stub layer that resolves its dependencies like it does, \
                 such as a registry layer of its own, or change the route that puts it on this stub layer.",
            ),
            Self::ComparePlatformAndDependencies => write!(
                formatter,
                "Compare the platform that Cargo builds this unit for and the dependencies that it uses, \
                 in the unit graphs that Cargo records for this build and for the stub layer. \
                 When the platform differs: {} When the dependencies differ: {}",
                Self::PlanUnitInStubLayer,
                Self::BuildOnStubLayerResolvingLikePackage
            ),
            Self::BuildLikeStubLayer => formatter.write_str(
                "Give this build the environment, flags and build-script inputs that the stub layer built with, \
                 so that Cargo reuses the unit.",
            ),
            Self::ReportDefect => formatter.write_str(
                "Cargo or Nix wrote output that the plan check cannot read. Report this output to the developers.",
            ),
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/cargo/reference/external-tools.html#json-messages
use crate::package_id::PackageId;
use crate::unit_graph::{DebugInfo, RuntimeChecks, TargetIdentity};
use lavashell_enum_values::enum_with_values;
use serde::Deserialize;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(from = "String")]
pub enum OptLevel {
    Level(u8),
    Named(String),
}

impl From<String> for OptLevel {
    fn from(text: String) -> Self {
        text.parse().map_or(Self::Named(text), Self::Level)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct ArtifactProfile {
    pub opt_level: OptLevel,
    pub debuginfo: Option<DebugInfo>,
    #[serde(flatten)]
    pub runtime_checks: RuntimeChecks,
    pub test: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct CompiledUnit {
    pub package_id: PackageId,
    pub target: TargetIdentity,
    pub profile: ArtifactProfile,
    pub features: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CompilerArtifact {
    #[serde(flatten)]
    pub unit: CompiledUnit,
    filenames: Vec<PathBuf>,
    pub fresh: bool,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum BuildKind {
        Full,
        CheckOnly,
    }

    pub const ALL;
}

impl CompilerArtifact {
    pub fn output_names(&self) -> impl Iterator<Item = PathBuf> {
        self.filenames
            .iter()
            .map(|file| file_name_with_directory(file))
    }

    #[must_use]
    pub fn build_kind(&self) -> BuildKind {
        if self
            .filenames
            .iter()
            .all(|file| file.extension() == Some(OsStr::new("rmeta")))
        {
            BuildKind::CheckOnly
        } else {
            BuildKind::Full
        }
    }
}

fn file_name_with_directory(file: &Path) -> PathBuf {
    let components: Vec<Component<'_>> = file.components().collect();
    components[components.len().saturating_sub(2)..]
        .iter()
        .collect()
}

#[derive(Debug, Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum BuildMessage {
    CompilerArtifact(Box<CompilerArtifact>),
    BuildFinished,
    #[serde(other)]
    Other,
}

#[derive(Debug, Default)]
pub struct CargoRun {
    pub artifacts: Vec<CompilerArtifact>,
}

#[must_use]
pub fn split_into_cargo_runs(messages: impl IntoIterator<Item = BuildMessage>) -> Vec<CargoRun> {
    let mut finished = Vec::new();
    let mut running = CargoRun::default();
    for message in messages {
        match message {
            BuildMessage::CompilerArtifact(artifact) => running.artifacts.push(*artifact),
            BuildMessage::BuildFinished => finished.push(std::mem::take(&mut running)),
            BuildMessage::Other => {}
        }
    }
    finished.push(running);
    finished
}

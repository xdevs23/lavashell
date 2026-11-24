// SPDX-License-Identifier: GPL-3.0-only
use lavashell_cargo_model::build_message::{
    ArtifactProfile, BuildKind, CargoRun, CompiledUnit, CompilerArtifact,
};
use lavashell_cargo_model::package_id::PackageId;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct StubLayerRecord {
    path: PathBuf,
    third_party_artifacts: BTreeMap<PackageId, Vec<CompilerArtifact>>,
}

impl StubLayerRecord {
    pub fn new(
        path: PathBuf,
        artifacts: impl IntoIterator<Item = CompilerArtifact>,
    ) -> Result<Self, StubLayerRecordError> {
        let mut third_party_artifacts = BTreeMap::<PackageId, Vec<CompilerArtifact>>::new();
        for artifact in artifacts
            .into_iter()
            .filter(|artifact| artifact.unit.package_id.is_external())
        {
            third_party_artifacts
                .entry(artifact.unit.package_id.clone())
                .or_default()
                .push(artifact);
        }
        if third_party_artifacts.is_empty() {
            return Err(StubLayerRecordError { path });
        }
        Ok(Self {
            path,
            third_party_artifacts,
        })
    }

    fn find_recompile_cause(
        &self,
        artifact: &CompilerArtifact,
        outputs_of_run: &RunOutputs,
    ) -> Option<RecompileCause<'_>> {
        let artifacts_below = self.third_party_artifacts.get(&artifact.unit.package_id)?;
        if artifacts_below
            .iter()
            .any(|below| wrote_an_output_of(below, artifact))
        {
            return Some(RecompileCause::PlannedUnitRebuilt);
        }
        let same_target_below: Vec<&CompilerArtifact> = artifacts_below
            .iter()
            .filter(|below| {
                below.build_kind() == artifact.build_kind()
                    && below.unit.target == artifact.unit.target
            })
            .collect();
        if same_target_below.is_empty() {
            return Some(RecompileCause::UnplannedTarget);
        }
        let (same_unit_below, other_features_below): (Vec<_>, Vec<_>) = same_target_below
            .iter()
            .copied()
            .filter(|below| below.unit.profile == artifact.unit.profile)
            .partition(|below| below.unit == artifact.unit);
        Some(
            match (
                outputs_of_run.find_use_of_units_below(&same_unit_below),
                outputs_of_run.find_use_of_units_below(&other_features_below),
            ) {
                (Some(use_of_unit_below), _) => RecompileCause::OtherHash { use_of_unit_below },
                (None, Some(use_of_unit_below)) => {
                    RecompileCause::OtherFeatures { use_of_unit_below }
                }
                (None, None) => RecompileCause::UnplannedProfile {
                    profiles_below: same_target_below
                        .iter()
                        .map(|below| &below.unit.profile)
                        .collect(),
                },
            },
        )
    }
}

fn wrote_an_output_of(below: &CompilerArtifact, artifact: &CompilerArtifact) -> bool {
    below
        .output_names()
        .any(|name| artifact.output_names().any(|output| output == name))
}

struct RunOutputs(BTreeSet<PathBuf>);

impl RunOutputs {
    fn of(run: &CargoRun) -> Self {
        Self(
            run.artifacts
                .iter()
                .flat_map(CompilerArtifact::output_names)
                .collect(),
        )
    }

    fn find_use_of_units_below(
        &self,
        artifacts_below: &[&CompilerArtifact],
    ) -> Option<UnitBelowUse> {
        if artifacts_below.is_empty() {
            None
        } else if artifacts_below
            .iter()
            .all(|below| below.output_names().any(|name| self.0.contains(&name)))
        {
            Some(UnitBelowUse::StillUsed)
        } else {
            Some(UnitBelowUse::NoLongerUsed)
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the stub layer record {path} names no third-party unit")]
pub struct StubLayerRecordError {
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum CheckedBuild {
    StubLayer,
    Consumer,
}

impl CheckedBuild {
    fn refuses(self, cause: &RecompileCause) -> bool {
        match self {
            Self::StubLayer => !cause.adds_unit(),
            Self::Consumer => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitBelowUse {
    StillUsed,
    NoLongerUsed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecompileCause<'records> {
    UnplannedTarget,
    UnplannedProfile {
        profiles_below: BTreeSet<&'records ArtifactProfile>,
    },
    OtherFeatures {
        use_of_unit_below: UnitBelowUse,
    },
    OtherHash {
        use_of_unit_below: UnitBelowUse,
    },
    PlannedUnitRebuilt,
}

impl RecompileCause<'_> {
    fn adds_unit(&self) -> bool {
        match self {
            Self::UnplannedTarget | Self::UnplannedProfile { .. } => true,
            Self::OtherFeatures { use_of_unit_below } | Self::OtherHash { use_of_unit_below } => {
                *use_of_unit_below == UnitBelowUse::StillUsed
            }
            Self::PlannedUnitRebuilt => false,
        }
    }

    fn distance_to_unit_below(&self) -> u8 {
        match self {
            Self::PlannedUnitRebuilt => 0,
            Self::OtherHash { .. } => 1,
            Self::OtherFeatures { .. } => 2,
            Self::UnplannedProfile { .. } => 3,
            Self::UnplannedTarget => 4,
        }
    }
}

impl Ord for RecompileCause<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distance_to_unit_below()
            .cmp(&other.distance_to_unit_below())
            .then_with(|| match (self, other) {
                (
                    Self::OtherFeatures {
                        use_of_unit_below: left,
                    },
                    Self::OtherFeatures {
                        use_of_unit_below: right,
                    },
                )
                | (
                    Self::OtherHash {
                        use_of_unit_below: left,
                    },
                    Self::OtherHash {
                        use_of_unit_below: right,
                    },
                ) => left.cmp(right),
                (
                    Self::UnplannedProfile {
                        profiles_below: left,
                    },
                    Self::UnplannedProfile {
                        profiles_below: right,
                    },
                ) => left.cmp(right),
                _ => Ordering::Equal,
            })
    }
}

impl PartialOrd for RecompileCause<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct RecompiledUnit<'records> {
    pub unit: &'records CompiledUnit,
    pub stub_layer_record: &'records Path,
    pub cause: RecompileCause<'records>,
}

#[must_use]
pub fn recompiled_units<'records>(
    build: &'records [CargoRun],
    stub_layers: &'records [StubLayerRecord],
    checked_build: CheckedBuild,
) -> BTreeMap<RecompiledUnit<'records>, BTreeSet<BuildKind>> {
    let mut recompiled = BTreeMap::<RecompiledUnit<'records>, BTreeSet<BuildKind>>::new();
    for run in build {
        let outputs_of_run = RunOutputs::of(run);
        for artifact in run.artifacts.iter().filter(|artifact| !artifact.fresh) {
            if let Some(unit) =
                find_refused_recompile(artifact, &outputs_of_run, stub_layers, checked_build)
            {
                let _first_of_its_kind: bool = recompiled
                    .entry(unit)
                    .or_default()
                    .insert(artifact.build_kind());
            }
        }
    }
    recompiled
}

fn find_refused_recompile<'records>(
    artifact: &'records CompilerArtifact,
    outputs_of_run: &RunOutputs,
    stub_layers: &'records [StubLayerRecord],
    checked_build: CheckedBuild,
) -> Option<RecompiledUnit<'records>> {
    stub_layers
        .iter()
        .filter_map(|layer| {
            layer
                .find_recompile_cause(artifact, outputs_of_run)
                .filter(|cause| checked_build.refuses(cause))
                .map(|cause| RecompiledUnit {
                    unit: &artifact.unit,
                    stub_layer_record: &layer.path,
                    cause,
                })
        })
        .min_by(|left, right| {
            (&left.cause, left.stub_layer_record).cmp(&(&right.cause, right.stub_layer_record))
        })
}

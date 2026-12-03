// SPDX-License-Identifier: GPL-3.0-only
use crate::Run;
use crate::findings::UncompiledFeature;
use std::collections::{BTreeSet, HashSet};

pub(crate) fn uncompiled_features(runs: &[Run]) -> Vec<UncompiledFeature> {
    let compiled: HashSet<(&str, &str)> = (runs.iter())
        .flat_map(|run| &run.crates)
        .flat_map(|facts| {
            (facts.features.iter()).map(|feature| (facts.package.as_str(), feature.as_str()))
        })
        .collect();
    let declared: BTreeSet<UncompiledFeature> = (runs.iter())
        .flat_map(|run| &run.declared_features)
        .flat_map(|package| {
            (package.features.iter()).map(move |feature| (package, feature.as_str()))
        })
        .filter(|(package, feature)| !compiled.contains(&(package.package.as_str(), *feature)))
        .map(|(package, feature)| UncompiledFeature {
            manifest: package.manifest.clone(),
            package: package.package.clone(),
            feature: feature.to_owned(),
        })
        .collect();
    declared.into_iter().collect()
}

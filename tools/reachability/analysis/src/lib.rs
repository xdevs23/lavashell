// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod features;
mod findings;
mod index;
mod walk;

#[cfg(test)]
mod tests;

pub use findings::{Findings, UncompiledFeature, UnconstructedVariant, UnreachableFunction};
use lavashell_reachability_facts::{CrateFacts, PackageFeatures};

pub struct Run {
    pub crates: Vec<CrateFacts>,
    pub declared_features: Vec<PackageFeatures>,
}

#[must_use]
pub fn find_unreachable_code(runs: &[Run]) -> Findings {
    let verdicts: Vec<walk::RunVerdicts<'_>> = (runs.iter())
        .map(|run| walk::RunVerdicts::of(&index::Index::of(&run.crates)))
        .collect();
    Findings::merge(&verdicts, features::uncompiled_features(runs))
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::walk::RunVerdicts;
use lavashell_reachability_facts::SourceLocation;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnreachableFunction {
    pub location: SourceLocation,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnconstructedVariant {
    pub location: Option<SourceLocation>,
    pub name: String,
    pub reads: BTreeSet<SourceLocation>,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UncompiledFeature {
    pub manifest: PathBuf,
    pub package: String,
    pub feature: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub unreachable_functions: Vec<UnreachableFunction>,
    pub unconstructed_variants: Vec<UnconstructedVariant>,
    pub uncompiled_features: Vec<UncompiledFeature>,
}

#[derive(Default)]
struct VariantState<'facts> {
    constructed: bool,
    reads: BTreeSet<&'facts SourceLocation>,
}

impl Findings {
    pub(crate) fn merge(
        runs: &[RunVerdicts<'_>],
        uncompiled_features: Vec<UncompiledFeature>,
    ) -> Self {
        let mut functions: BTreeMap<(&SourceLocation, &str), bool> = BTreeMap::new();
        let mut variants: BTreeMap<(Option<&SourceLocation>, &str), VariantState<'_>> =
            BTreeMap::new();
        for run in runs {
            for function in &run.functions {
                *functions
                    .entry((function.location, function.name))
                    .or_default() |= function.reached;
            }
            for verdict in &run.variants {
                let state = variants
                    .entry((verdict.variant.location.as_ref(), &verdict.variant.name))
                    .or_default();
                state.constructed |= verdict.constructed;
                state.reads.extend(&verdict.reads);
            }
        }
        let unreachable_functions = (functions.into_iter())
            .filter(|(_, reached)| !reached)
            .map(|((location, name), _)| UnreachableFunction {
                location: location.clone(),
                name: name.to_owned(),
            })
            .collect();
        let unconstructed_variants = (variants.into_iter())
            .filter(|(_, state)| !state.constructed)
            .map(|((location, name), state)| UnconstructedVariant {
                location: location.cloned(),
                name: name.to_owned(),
                reads: state.reads.into_iter().cloned().collect(),
            })
            .collect();
        Self {
            unreachable_functions,
            unconstructed_variants,
            uncompiled_features,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.unreachable_functions.is_empty()
            && self.unconstructed_variants.is_empty()
            && self.uncompiled_features.is_empty()
    }
}

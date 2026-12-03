// SPDX-License-Identifier: GPL-3.0-only
use super::conditions::dependency_condition_hooks;
use super::{TestHook, is_test_feature};
use crate::error::Error;
use crate::findings::Finding;
use crate::metadata::{DependencyKind, Package};
use std::collections::BTreeSet;

fn package_hooks(package: &Package, test_crates: &BTreeSet<&str>) -> Result<Vec<TestHook>, Error> {
    let mut hooks: Vec<TestHook> = (package.features.keys())
        .filter(|feature| is_test_feature(feature))
        .map(|feature| TestHook::Feature {
            feature: feature.clone(),
        })
        .collect();
    let dependencies: BTreeSet<&str> = (package.dependencies.iter())
        .filter(|dependency| dependency.kind != Some(DependencyKind::Dev))
        .map(|dependency| dependency.name.as_str())
        .filter(|name| test_crates.contains(name))
        .collect();
    hooks.extend(dependencies.into_iter().map(|name| TestHook::Dependency {
        name: name.to_owned(),
    }));
    for dependency in &package.dependencies {
        if let Some(target) = &dependency.target {
            hooks.extend(
                dependency_condition_hooks(&dependency.name, target).map_err(|source| {
                    Error::ParseDependencyTarget {
                        manifest: package.manifest_path.clone(),
                        target: target.clone(),
                        source,
                    }
                })?,
            );
        }
    }
    Ok(hooks)
}

pub(super) fn manifest_findings(packages: &[&Package]) -> Result<Vec<Finding>, Error> {
    let test_crates: BTreeSet<&str> = (packages.iter())
        .filter(|package| package.is_test())
        .map(|package| package.name.as_str())
        .collect();
    let mut findings = Vec::new();
    for package in packages.iter().filter(|package| !package.is_test()) {
        findings.extend(
            (package_hooks(package, &test_crates)?.into_iter()).map(|hook| Finding {
                path: package.manifest_path.clone(),
                line: None,
                rule: hook.into(),
            }),
        );
    }
    Ok(findings)
}

// SPDX-License-Identifier: GPL-3.0-only
use super::missing_activations;
use crate::error::Error;
use lavashell_cargo_model::dependency_kind::DependencyKind;
use lavashell_cargo_model::fixed_flag::FixedFlag;
use lavashell_cargo_model::manifest::{ExactVersion, FeatureActivation, FeatureActivations};
use lavashell_cargo_model::projection::{LayerRun, RunActivations};
use lavashell_cargo_model::unit_graph::UnitGraph;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const TARGET: &str = "x86_64-unknown-linux-gnu";

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Graph(#[from] serde_json::Error),
    #[error(transparent)]
    Refresh(#[from] Error),
}

struct Library<'name> {
    package: &'name str,
    platform: Option<&'name str>,
    features: &'name [&'name str],
}

impl Library<'_> {
    fn unit(&self) -> Value {
        json!({
            "pkg_id": format!(
                "registry+https://github.com/rust-lang/crates.io-index#{}@0.2.19",
                self.package
            ),
            "target": { "kind": ["lib"], "crate_types": ["lib"], "name": self.package },
            "profile": {
                "name": "packaged", "opt_level": "3", "lto": "false", "codegen_backend": null,
                "codegen_units": null, "debuginfo": 0, "split_debuginfo": null,
                "debug_assertions": false, "overflow_checks": false, "rpath": false,
                "incremental": false, "panic": "unwind",
                "strip": { "resolved": { "Named": "debuginfo" } }
            },
            "platform": self.platform,
            "mode": "build",
            "features": self.features,
            "dependencies": []
        })
    }
}

fn target_library<'name>(package: &'name str, features: &'name [&'name str]) -> Library<'name> {
    Library {
        package,
        platform: Some(TARGET),
        features,
    }
}

fn graph(libraries: &[Library]) -> Result<UnitGraph, serde_json::Error> {
    serde_json::from_value(json!({
        "version": 1,
        "units": libraries.iter().map(Library::unit).collect::<Vec<_>>(),
        "roots": []
    }))
}

fn runs(
    build: &[Library],
    test: &[Library],
) -> Result<BTreeMap<LayerRun, UnitGraph>, serde_json::Error> {
    Ok(BTreeMap::from([
        (LayerRun::Build, graph(build)?),
        (LayerRun::Test, graph(test)?),
    ]))
}

fn activation(package: &str, features: &[&str]) -> FeatureActivation {
    FeatureActivation {
        package: package.to_owned(),
        version: ExactVersion("0.2.19".to_owned()),
        default_features: FixedFlag,
        features: features.iter().map(|&feature| feature.to_owned()).collect(),
    }
}

fn activations_of(kind: DependencyKind, activation: FeatureActivation) -> FeatureActivations {
    FeatureActivations::from([(
        kind,
        BTreeMap::from([(activation.dependency_key(), activation)]),
    )])
}

#[test]
fn activates_the_features_of_each_run_only_in_that_run() -> Result<(), TestError> {
    let built_with_libm = [target_library("num-traits", &["default", "libm", "std"])];
    let tested_without_libm = [target_library("num-traits", &["default", "std"])];
    let engine = runs(&[target_library("num-traits", &["default", "std"])], &[])?;
    let consumer = runs(&built_with_libm, &tested_without_libm)?;
    assert_eq!(
        missing_activations(&engine, &consumer)?,
        RunActivations::from([
            (
                LayerRun::Build,
                activations_of(
                    DependencyKind::Normal,
                    activation("num-traits", &["default", "libm", "std"])
                )
            ),
            (
                LayerRun::Test,
                activations_of(
                    DependencyKind::Normal,
                    activation("num-traits", &["default", "std"])
                )
            ),
        ])
    );
    Ok(())
}

#[test]
fn activates_in_a_run_a_package_that_the_engine_builds_only_in_another_run() -> Result<(), TestError>
{
    let engine = runs(&[], &[target_library("libm", &["default"])])?;
    let consumer = runs(
        &[target_library("libm", &["arch", "default"])],
        &[target_library("libm", &["default"])],
    )?;
    assert_eq!(
        missing_activations(&engine, &consumer)?,
        RunActivations::from([(
            LayerRun::Build,
            activations_of(
                DependencyKind::Normal,
                activation("libm", &["arch", "default"])
            )
        )])
    );
    Ok(())
}

#[test]
fn activates_a_package_built_for_the_host_as_a_build_dependency() -> Result<(), TestError> {
    let host_library = |features| Library {
        package: "syn",
        platform: None,
        features,
    };
    let engine = runs(&[host_library(&["parsing"])], &[])?;
    let consumer = runs(&[host_library(&["full", "parsing"])], &[])?;
    assert_eq!(
        missing_activations(&engine, &consumer)?,
        RunActivations::from([(
            LayerRun::Build,
            activations_of(
                DependencyKind::Build,
                activation("syn", &["full", "parsing"])
            )
        )])
    );
    Ok(())
}

#[test]
fn leaves_out_the_packages_that_the_engine_does_not_build() -> Result<(), TestError> {
    let engine = runs(&[target_library("ash", &["debug"])], &[])?;
    let consumer = runs(
        &[
            target_library("ash", &["debug"]),
            target_library("naga", &["spv-out"]),
        ],
        &[target_library("half", &["std"])],
    )?;
    assert!(missing_activations(&engine, &consumer)?.is_empty());
    Ok(())
}

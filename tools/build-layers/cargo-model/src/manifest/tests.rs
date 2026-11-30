// SPDX-License-Identifier: GPL-3.0-only
use super::{ExactVersion, FeatureActivation, FeatureActivations};
use crate::dependency_kind::DependencyKind;
use crate::fixed_flag::FixedFlag;
use serde_json::json;

#[test]
fn reads_stored_feature_activations() -> Result<(), serde_json::Error> {
    let stored = json!({
        "build-dependencies": {
            "syn-3_0_6": {
                "package": "syn",
                "default-features": false,
                "features": ["full"],
                "version": "=3.0.6"
            }
        }
    });
    let activations: FeatureActivations = serde_json::from_value(stored.clone())?;
    assert_eq!(
        activations[&DependencyKind::Build]["syn-3_0_6"].version.0,
        "3.0.6"
    );
    assert_eq!(serde_json::to_value(&activations)?, stored);
    Ok(())
}

#[test]
fn keys_each_version_of_a_package_apart() {
    let activation = |version: &str| FeatureActivation {
        package: "toml_datetime".to_owned(),
        version: ExactVersion(version.to_owned()),
        default_features: FixedFlag,
        features: Vec::new(),
    };
    assert_eq!(
        activation("1.1.1+spec-1.1.0").dependency_key(),
        "toml_datetime-1_1_1_spec_1_1_0"
    );
    assert_ne!(
        activation("0.7.5").dependency_key(),
        activation("0.6.11").dependency_key()
    );
}

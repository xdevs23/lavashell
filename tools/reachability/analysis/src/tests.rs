// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    Run, UncompiledFeature, UnconstructedVariant, UnreachableFunction, find_unreachable_code,
};
use lavashell_reachability_facts::{
    Body, BodyKind, CodeOrigin, CrateFacts, ItemKey, PackageFeatures, PublicApi, SourceFile,
    SourceLocation, TypeFacts, Uses, VariantFacts, VariantRead,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

const SHARED_FILE: &str = "shared/src/lib.rs";

fn at(line: usize) -> SourceLocation {
    SourceLocation {
        file: SourceFile::Workspace(PathBuf::from(SHARED_FILE)),
        line,
        column: 1,
    }
}

fn key(run: &str, item: &str) -> ItemKey {
    ItemKey(format!("{run}:{item}"))
}

fn function(run: &str, name: &str, line: usize, uses: Uses) -> Body {
    Body {
        key: key(run, name),
        kind: BodyKind::Function,
        origin: CodeOrigin::Written,
        name: name.to_owned(),
        location: Some(at(line)),
        evaluated_with: None,
        uses,
        variant_reads: Vec::new(),
    }
}

fn calls(run: &str, callees: &[&str]) -> Uses {
    Uses {
        items: callees.iter().map(|callee| key(run, callee)).collect(),
        ..Uses::default()
    }
}

fn request_enum(run: &str) -> TypeFacts {
    TypeFacts {
        key: key(run, "Request"),
        origin: CodeOrigin::Written,
        field_types: Vec::new(),
        destructor: None,
        variants: ["Damage", "Pixels"]
            .into_iter()
            .zip([2, 3])
            .map(|(name, line)| VariantFacts {
                key: key(run, name),
                name: format!("shared::Request::{name}"),
                location: Some(at(line)),
            })
            .collect(),
    }
}

fn crate_facts(run: &str, bodies: Vec<Body>, public_api: Option<PublicApi>) -> CrateFacts {
    CrateFacts {
        package: "shared".to_owned(),
        crate_name: "shared".to_owned(),
        bodies,
        types: vec![request_enum(run)],
        entry_points: vec![key(run, "main")],
        public_api,
        ..CrateFacts::default()
    }
}

fn unreachable(name: &str, line: usize) -> UnreachableFunction {
    UnreachableFunction {
        location: at(line),
        name: name.to_owned(),
    }
}

#[test]
fn a_function_that_one_target_reaches_is_not_reported_for_the_other_target() {
    let host = Run {
        crates: vec![crate_facts(
            "host",
            vec![
                function("host", "main", 10, Uses::default()),
                function("host", "present", 11, Uses::default()),
            ],
            None,
        )],
        declared_features: Vec::new(),
    };
    let device = Run {
        crates: vec![crate_facts(
            "device",
            vec![
                function("device", "main", 10, calls("device", &["present"])),
                function("device", "present", 11, Uses::default()),
                function("device", "device_only", 12, Uses::default()),
            ],
            None,
        )],
        declared_features: Vec::new(),
    };
    let findings = find_unreachable_code(&[host, device]);
    assert_eq!(
        findings.unreachable_functions,
        [unreachable("device_only", 12)]
    );
}

#[test]
fn a_variant_constructed_for_one_target_or_nameable_through_a_public_library_is_not_reported() {
    let constructing = Uses {
        variants: vec![key("device", "Damage")],
        ..Uses::default()
    };
    let device = Run {
        crates: vec![crate_facts(
            "device",
            vec![function("device", "main", 10, constructing)],
            None,
        )],
        declared_features: Vec::new(),
    };
    let mut handling = function("host", "main", 10, Uses::default());
    handling.variant_reads = vec![VariantRead {
        variant: key("host", "Pixels"),
        location: at(20),
    }];
    let host = Run {
        crates: vec![crate_facts("host", vec![handling], None)],
        declared_features: Vec::new(),
    };
    let findings = find_unreachable_code(&[host, device]);
    assert_eq!(
        findings.unconstructed_variants,
        [UnconstructedVariant {
            location: Some(at(3)),
            name: "shared::Request::Pixels".to_owned(),
            reads: BTreeSet::from([at(20)]),
        }]
    );
    let exported = Run {
        crates: vec![crate_facts(
            "exported",
            vec![function("exported", "main", 10, Uses::default())],
            Some(PublicApi {
                nameable_types: vec![key("exported", "Request")],
                ..PublicApi::default()
            }),
        )],
        declared_features: Vec::new(),
    };
    assert!(find_unreachable_code(&[exported]).is_empty());
}

fn shared_features(features: &[&str]) -> PackageFeatures {
    PackageFeatures {
        package: "shared".to_owned(),
        manifest: PathBuf::from("shared/Cargo.toml"),
        features: features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
    }
}

fn compiled_with(run: &str, features: &[&str]) -> Run {
    Run {
        crates: vec![CrateFacts {
            features: features
                .iter()
                .map(|feature| (*feature).to_owned())
                .collect(),
            ..crate_facts(run, vec![function(run, "main", 10, Uses::default())], None)
        }],
        declared_features: vec![shared_features(&["default", "desktop", "serde", "unused"])],
    }
}

#[test]
fn a_feature_that_one_run_compiles_is_not_reported_and_one_that_no_run_compiles_is() {
    let host = compiled_with("host", &["default", "desktop"]);
    let device = compiled_with("device", &["default", "serde"]);
    assert_eq!(
        find_unreachable_code(&[host, device]).uncompiled_features,
        [UncompiledFeature {
            manifest: PathBuf::from("shared/Cargo.toml"),
            package: "shared".to_owned(),
            feature: "unused".to_owned(),
        }]
    );
}

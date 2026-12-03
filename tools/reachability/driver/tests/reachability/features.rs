// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{ConditionalDependency, Crate, Failure, Report, report_of, uncompiled};

#[test]
fn a_feature_that_only_a_test_condition_an_unbuilt_target_or_a_consumer_enables_is_reported()
-> Result<(), Failure> {
    const CORE: Crate =
        Crate::library("core", &[], "pub fn log() -> u32 { 1 }\n").with_features(&[
            ("default", &["logging"]),
            ("logging", &[]),
            ("mobile", &[]),
            ("probes", &[]),
        ]);
    const SHELL: Crate =
        Crate::public_library("shell", &["core"], "pub fn run() -> u32 { core::log() }\n")
            .with_features(&[("arbitrary", &[])])
            .with_conditional_dependencies(&[
                ConditionalDependency {
                    condition: "cfg(test)",
                    name: "core",
                    features: &["probes"],
                },
                ConditionalDependency {
                    condition: "cfg(target_os = \"android\")",
                    name: "core",
                    features: &["mobile"],
                },
            ]);
    assert_eq!(
        report_of(&[SHELL, CORE])?,
        Report::findings(vec![
            uncompiled("core/Cargo.toml", "mobile", "core"),
            uncompiled("core/Cargo.toml", "probes", "core"),
            uncompiled("shell/Cargo.toml", "arbitrary", "shell"),
        ])
    );
    Ok(())
}

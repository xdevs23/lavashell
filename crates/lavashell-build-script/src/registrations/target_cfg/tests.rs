// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::registrations::test_configuration::Built;
use std::collections::BTreeMap;

fn linux_with_tls() -> Built {
    Built(BTreeMap::from([
        ("target_os", vec!["linux"]),
        ("target_family", vec!["unix"]),
        ("unix", vec![]),
        ("feature", vec!["tls", "desktop"]),
    ]))
}

fn holds(predicate: &CfgPredicate) -> bool {
    predicate.holds(&linux_with_tls())
}

#[test]
fn a_name_and_value_holds_when_the_build_has_that_value_among_its_values()
-> Result<(), TargetCfgError> {
    assert!(holds(&CfgPredicate::of_target(
        r#"cfg(target_os = "linux")"#
    )?));
    assert!(!holds(&CfgPredicate::of_target(
        r#"cfg(target_os = "android")"#
    )?));
    assert!(holds(&CfgPredicate::of_target(
        r#"cfg(feature = "desktop")"#
    )?));
    assert!(!holds(&CfgPredicate::of_target(
        r#"cfg(feature = "mobile")"#
    )?));
    assert!(!holds(&CfgPredicate::of_target(
        r#"cfg(target_arch = "aarch64")"#
    )?));
    Ok(())
}

#[test]
fn a_name_holds_when_the_build_sets_it() -> Result<(), TargetCfgError> {
    assert!(holds(&CfgPredicate::of_target("cfg(unix)")?));
    assert!(!holds(&CfgPredicate::of_target("cfg(windows)")?));
    assert!(!holds(&CfgPredicate::of_target("cfg(test)")?));
    Ok(())
}

#[test]
fn any_all_and_not_combine_their_operands() -> Result<(), TargetCfgError> {
    assert!(holds(&CfgPredicate::of_target(
        r#"cfg(any(target_os = "android", unix))"#
    )?));
    assert!(!holds(&CfgPredicate::of_target(
        r#"cfg(any(target_os = "android", windows))"#
    )?));
    assert!(!holds(&CfgPredicate::of_target("cfg(any())")?));
    assert!(holds(&CfgPredicate::of_target(
        r#"cfg(all(unix, target_os = "linux"))"#
    )?));
    assert!(!holds(&CfgPredicate::of_target(
        r#"cfg(all(unix, target_os = "android"))"#
    )?));
    assert!(holds(&CfgPredicate::of_target("cfg(all())")?));
    assert!(holds(&CfgPredicate::of_target(
        r#"cfg(not(target_os = "android"))"#
    )?));
    assert!(!holds(&CfgPredicate::of_target("cfg(not(unix))")?));
    Ok(())
}

#[test]
fn a_target_that_is_not_a_cfg_expression_is_refused() {
    for target in ["x86_64-unknown-linux-gnu", "unix", r#"target_os = "linux""#] {
        assert!(matches!(
            CfgPredicate::of_target(target),
            Err(TargetCfgError::NotCfg | TargetCfgError::Parse(_))
        ));
    }
}

#[test]
fn a_cfg_expression_with_another_predicate_shape_is_refused() {
    for target in [
        "cfg(unix, windows)",
        "cfg(not(unix, windows))",
        "cfg(not())",
        "cfg(target_os = 1)",
        "cfg(some(unix))",
        "cfg(target::os)",
    ] {
        assert!(matches!(
            CfgPredicate::of_target(target),
            Err(TargetCfgError::UnsupportedPredicate)
        ));
    }
}

#[test]
fn a_cfg_expression_that_is_not_rust_is_refused() {
    assert!(matches!(
        CfgPredicate::of_target("cfg(unix"),
        Err(TargetCfgError::Parse(_))
    ));
}

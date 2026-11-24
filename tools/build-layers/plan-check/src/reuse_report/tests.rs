// SPDX-License-Identifier: GPL-3.0-only
use super::{ProfileSettings, ProfileSettingsList};
use lavashell_cargo_model::build_message::ArtifactProfile;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn profile(opt_level: &str, debuginfo: &Value) -> Result<ArtifactProfile, serde_json::Error> {
    serde_json::from_value(json!({
        "opt_level": opt_level,
        "debuginfo": debuginfo,
        "debug_assertions": false,
        "overflow_checks": false,
        "test": false,
    }))
}

#[test]
fn a_named_opt_level_is_quoted_as_cargo_toml_expects() -> Result<(), serde_json::Error> {
    assert_eq!(
        ProfileSettings(&profile("s", &json!(0))?).to_string(),
        "[opt-level = \"s\", debug = 0, debug-assertions = false, overflow-checks = false, test = false]"
    );
    Ok(())
}

#[test]
fn a_named_debug_level_is_quoted_as_cargo_toml_expects() -> Result<(), serde_json::Error> {
    assert_eq!(
        ProfileSettings(&profile("2", &json!("line-tables-only"))?).to_string(),
        "[opt-level = 2, debug = \"line-tables-only\", debug-assertions = false, overflow-checks = false, test = false]"
    );
    Ok(())
}

#[test]
fn settings_without_debug_info_leave_the_debug_key_out() -> Result<(), serde_json::Error> {
    assert_eq!(
        ProfileSettings(&profile("3", &Value::Null)?).to_string(),
        "[opt-level = 3, debug-assertions = false, overflow-checks = false, test = false]"
    );
    Ok(())
}

#[test]
fn the_settings_of_several_profiles_are_listed_from_the_lowest_opt_level()
-> Result<(), serde_json::Error> {
    let optimized = profile("3", &json!(0))?;
    let unoptimized = profile("0", &json!(2))?;
    assert_eq!(
        ProfileSettingsList(&BTreeSet::from([&optimized, &unoptimized])).to_string(),
        "[opt-level = 0, debug = 2, debug-assertions = false, overflow-checks = false, test = false], \
         [opt-level = 3, debug = 0, debug-assertions = false, overflow-checks = false, test = false]"
    );
    Ok(())
}

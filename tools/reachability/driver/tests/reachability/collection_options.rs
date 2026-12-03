// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, Scenario, WORKSPACE_DIRECTORY, unreachable};
use std::ffi::OsStr;

#[test]
fn a_run_without_default_features_checks_the_code_that_only_they_turn_off() -> Result<(), Failure> {
    const ROOT: Crate = Crate::public_library(
        "root",
        &["internal"],
        "#[cfg(feature = \"desktop\")]
pub fn run() -> u32 { internal::desktop_path() }
#[cfg(not(feature = \"desktop\"))]
pub fn run() -> u32 { internal::plain_path() }
#[cfg(not(feature = \"desktop\"))]
pub(crate) fn unused_without_desktop() -> u32 { 3 }
",
    )
    .with_features(&[("default", &["desktop"]), ("desktop", &[])]);
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn desktop_path() -> u32 { 1 }\npub fn plain_path() -> u32 { 2 }\n",
    );
    let scenario = Scenario::create(&[ROOT, INTERNAL])?;
    let default = scenario.collect("default")?;
    let without_defaults = scenario.collect_with_arguments(
        "without-defaults",
        &[
            OsStr::new("--no-default-features"),
            OsStr::new("--package"),
            OsStr::new("root"),
        ],
    )?;
    assert_eq!(
        scenario.report(std::slice::from_ref(&default))?,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn plain_path", "pub")?,
            "internal::plain_path",
        )])
    );
    assert_eq!(
        scenario.report(&[default, without_defaults])?,
        Report::findings(vec![unreachable(
            &ROOT.at("fn unused_without_desktop", "pub")?,
            "root::unused_without_desktop",
        )])
    );
    Ok(())
}

#[test]
fn a_source_root_above_the_workspace_prefixes_every_location() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn called() -> u32 { 1 }\npub fn uncalled() -> u32 { 2 }\n",
    );
    let scenario = Scenario::create(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::called() }\n",
        ),
        INTERNAL,
    ])?;
    let facts = scenario.collect_with_arguments(
        "nested",
        &[OsStr::new("--source-root"), scenario.root().as_os_str()],
    )?;
    assert_eq!(
        scenario.report(&[facts])?,
        Report::findings(vec![unreachable(
            &format!(
                "{WORKSPACE_DIRECTORY}/{}",
                INTERNAL.at("pub fn uncalled", "pub")?
            ),
            "internal::uncalled",
        )])
    );
    Ok(())
}

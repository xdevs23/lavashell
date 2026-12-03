// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Scenario};
use std::ffi::OsStr;

const UNDECIDED_EXIT_CODE: i32 = 2;

#[test]
fn a_collection_whose_compiler_wrapper_another_tool_displaces_is_undecided() -> Result<(), Failure>
{
    let scenario = Scenario::create(&[Crate::public_library(
        "root",
        &[],
        "pub fn run() -> u32 { 1 }\n",
    )])?;
    let displacing = scenario.write_script(
        "displacing-wrapper",
        "#!/bin/sh\ncase \"$1\" in\n  */lavashell-reachability) shift ;;\nesac\nexec \"$@\"\n",
    )?;
    let outcome = scenario.collect_with("displaced", &[("RUSTC_WRAPPER", displacing.as_os_str())]);
    assert!(
        matches!(
            &outcome,
            Err(Failure::Collect { status, errors })
                if status.code() == Some(UNDECIDED_EXIT_CODE)
                    && errors.contains(
                        "cargo checked root without running the program named in RUSTC_WORKSPACE_WRAPPER"
                    )
        ),
        "{outcome:?}"
    );
    Ok(())
}

#[test]
fn a_collection_that_runs_its_own_compiler_wrapper_succeeds() -> Result<(), Failure> {
    let scenario = Scenario::create(&[Crate::public_library(
        "root",
        &[],
        "pub fn run() -> u32 { 1 }\n",
    )])?;
    let passing = scenario.write_script("passing-wrapper", "#!/bin/sh\nexec \"$@\"\n")?;
    let facts = scenario.collect_with("passed", &[("RUSTC_WRAPPER", OsStr::new(&passing))])?;
    assert!(facts.is_dir());
    Ok(())
}

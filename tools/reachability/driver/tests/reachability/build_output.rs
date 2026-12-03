// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, Scenario, unreachable};

#[test]
fn code_generated_into_the_build_output_is_one_location_in_every_target_directory()
-> Result<(), Failure> {
    let scenario = Scenario::create(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::generated_used() }\n",
        ),
        Crate::library(
            "internal",
            &[],
            "include!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n",
        )
        .with_build_script(
            r#"fn main() -> std::io::Result<()> {
    let output = std::env::var_os("OUT_DIR").ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::write(
        std::path::Path::new(&output).join("generated.rs"),
        "pub fn generated_used() -> u32 { 1 }\npub fn generated_unused() -> u32 { 2 }\n",
    )
}
"#,
        ),
    ])?;
    let first = scenario.collect("first")?;
    let second = scenario.collect("second")?;
    assert_eq!(
        scenario.report(&[first, second])?,
        Report::findings(vec![unreachable(
            "internal:OUT_DIR/generated.rs:2:1",
            "internal::generated_unused",
        )])
    );
    Ok(())
}

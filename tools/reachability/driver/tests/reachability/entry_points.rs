// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, report_of, unreachable};

#[test]
fn a_direct_call_from_a_public_library_reaches_the_callee() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn called() -> u32 { 1 }\npub fn uncalled() -> u32 { 2 }\n",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::called() }\n",
        ),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn uncalled", "pub fn")?,
            "internal::uncalled",
        )])
    );
    Ok(())
}

#[test]
fn a_function_that_only_a_test_crate_calls_is_reported() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn called() -> u32 { 1 }\npub fn only_tests_call_this() -> u32 { 7 }\n",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::called() }\n",
        ),
        INTERNAL,
        Crate::test_library(
            "fixtures",
            &["internal"],
            "pub fn fixture() -> u32 { internal::only_tests_call_this() }\n",
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn only_tests_call_this", "pub fn")?,
            "internal::only_tests_call_this",
        )])
    );
    Ok(())
}

#[test]
fn a_reexport_by_a_public_library_reaches_the_function() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn exported() -> u32 { 1 }\npub fn hidden() -> u32 { 2 }\n",
    );
    let report = report_of(&[
        Crate::public_library("root", &["internal"], "pub use internal::exported;\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn hidden", "pub fn")?,
            "internal::hidden",
        )])
    );
    Ok(())
}

#[test]
fn the_main_function_of_a_binary_reaches_what_it_calls() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn for_tool() -> u32 { 1 }\npub fn unused_by_tool() -> u32 { 2 }\n",
    );
    let report = report_of(&[
        INTERNAL,
        Crate::binary(
            "tool",
            &["internal"],
            "fn main() {\n    std::process::exit(i32::from(internal::for_tool() == 1));\n}\n",
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn unused_by_tool", "pub fn")?,
            "internal::unused_by_tool",
        )])
    );
    Ok(())
}

#[test]
fn an_implementation_of_a_foreign_trait_for_a_public_type_is_callable_by_consumers()
-> Result<(), Failure> {
    const ROOT: Crate = Crate::public_library(
        "root",
        &[],
        r#"pub struct Exposed;
impl core::fmt::Display for Exposed {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { formatter.write_str("exposed") }
}
struct Hidden;
impl core::fmt::Display for Hidden {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { formatter.write_str("hidden") }
}
"#,
    );
    assert_eq!(
        report_of(&[ROOT])?,
        Report::findings(vec![unreachable(
            &ROOT.at("\"hidden\"", "fn fmt")?,
            "<root::Hidden as core::fmt::Display>::fmt",
        )])
    );
    Ok(())
}

#[test]
fn an_unnamed_constant_is_evaluated_in_every_build() -> Result<(), Failure> {
    const ROOT: Crate = Crate::public_library(
        "root",
        &[],
        "pub fn run() -> u32 { 1 }\nconst fn fits() -> bool { true }\nconst _: () = assert!(fits());\nfn uncalled() -> u32 { 2 }\n",
    );
    assert_eq!(
        report_of(&[ROOT])?,
        Report::findings(vec![unreachable(
            &ROOT.at("fn uncalled", "fn")?,
            "root::uncalled",
        )])
    );
    Ok(())
}

#[test]
fn a_workspace_whose_code_non_test_entry_points_all_reach_passes() -> Result<(), Failure> {
    let report = report_of(&[Crate::public_library(
        "only",
        &[],
        "pub fn run() -> u32 { helper() }\nfn helper() -> u32 { 1 }\n",
    )])?;
    assert_eq!(report, Report::clean());
    Ok(())
}

#[test]
fn a_symbol_that_an_internal_crate_keeps_or_exports_reaches_nothing() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        r#"pub fn called() -> u32 { 1 }
fn dead() {}
#[used]
static KEEP: fn() = dead;
extern "C" fn initialize() {}
#[used]
#[unsafe(link_section = ".init_array")]
static INITIALIZE: extern "C" fn() = initialize;
#[unsafe(no_mangle)]
extern "C" fn unmangled() {}
#[unsafe(export_name = "renamed")]
extern "C" fn exported() {}
"#,
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::called() }\n",
        ),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unreachable(&INTERNAL.at("fn dead", "fn")?, "internal::dead"),
            unreachable(
                &INTERNAL.at("extern \"C\" fn initialize", "extern")?,
                "internal::initialize",
            ),
            unreachable(
                &INTERNAL.at("extern \"C\" fn unmangled", "extern")?,
                "internal::unmangled",
            ),
            unreachable(
                &INTERNAL.at("extern \"C\" fn exported", "extern")?,
                "internal::exported",
            ),
        ])
    );
    Ok(())
}

#[test]
fn an_exported_symbol_of_a_public_library_reaches_what_it_calls() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn for_export() -> u32 { 1 }\npub fn for_rename() -> u32 { 2 }\npub fn unused() -> u32 { 3 }\n",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            r#"#[unsafe(no_mangle)]
extern "C" fn unmangled() -> u32 { internal::for_export() }
#[unsafe(export_name = "renamed")]
extern "C" fn exported() -> u32 { internal::for_rename() }
"#,
        ),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn unused", "pub fn")?,
            "internal::unused",
        )])
    );
    Ok(())
}

#[test]
fn a_constructor_that_a_foreign_macro_registers_reaches_what_it_calls() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &["registry"],
        "registry::register!(registered);
fn registered() {}
fn unregistered() {}
pub fn called() -> u32 { 1 }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::called() }\n",
        ),
        INTERNAL,
        Crate::foreign_library(
            "registry",
            r#"#[macro_export]
macro_rules! register {
    ($function:path) => {
        const _: () = {
            extern "C" fn constructor() { $function() }
            #[used]
            #[unsafe(link_section = ".init_array")]
            static CONSTRUCTOR: extern "C" fn() = constructor;
        };
    };
}
"#,
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("fn unregistered", "fn")?,
            "internal::unregistered",
        )])
    );
    Ok(())
}

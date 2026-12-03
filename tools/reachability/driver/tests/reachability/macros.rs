// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, report_of, unreachable};

#[test]
fn a_function_that_a_workspace_macro_generates_is_checked() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &["macros", "generator"],
        "macros::accessors!(Settings);
macros::generated!();
mod direct { generator::generate!(); }
pub fn run() -> u32 { Settings.used() }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::run() }\n",
        ),
        INTERNAL,
        Crate::library(
            "macros",
            &["generator"],
            "#[macro_export]
macro_rules! accessors {
    ($name:ident) => {
        pub struct $name;
        impl $name {
            pub fn used(&self) -> u32 { 1 }
            pub fn unused(&self) -> u32 { 2 }
        }
    };
}
#[macro_export]
macro_rules! generated {
    () => { generator::generate!(); };
}
",
        ),
        Crate::foreign_proc_macro(
            "generator",
            r#"use proc_macro::TokenStream;
#[proc_macro]
pub fn generate(_input: TokenStream) -> TokenStream {
    "pub fn generated_unused() -> u32 { 3 }".parse().unwrap_or_default()
}
"#,
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unreachable(
                &INTERNAL.at("macros::accessors!", "macros")?,
                "internal::Settings::unused",
            ),
            unreachable(
                &INTERNAL.at("macros::generated!", "macros")?,
                "internal::generated_unused",
            ),
        ])
    );
    Ok(())
}

#[test]
fn an_implementation_marked_as_derived_by_hand_is_checked() -> Result<(), Failure> {
    const ROOT: Crate = Crate::public_library(
        "root",
        &[],
        r"pub fn run() -> u32 { 1 }
struct Hidden;
#[automatically_derived]
impl Clone for Hidden {
    fn clone(&self) -> Self { Hidden }
}
#[derive(Clone)]
struct Derived;
macro_rules! declare {
    () => {
        #[derive(Clone)]
        struct Declared;
    };
}
declare!();
",
    );
    assert_eq!(
        report_of(&[ROOT])?,
        Report::findings(vec![unreachable(
            &ROOT.at("fn clone", "fn")?,
            "<root::Hidden as core::clone::Clone>::clone",
        )])
    );
    Ok(())
}

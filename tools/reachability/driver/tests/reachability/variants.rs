// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, handling, report_of, unconstructed, unreachable};

const PIXELS: &str = "internal::Request::Pixels";

const fn calling_root(source: &'static str) -> Crate {
    Crate::public_library("root", &["internal"], source)
}

#[test]
fn a_variant_that_only_a_test_crate_constructs_is_reported_with_the_code_that_handles_it()
-> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub enum Request {
    Damage,
    Pixels(u32),
}
pub fn handle(request: &Request) -> u32 {
    match request {
        Request::Damage => 1,
        Request::Pixels(count) => *count,
    }
}
pub fn request_damage() -> u32 { handle(&Request::Damage) }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::request_damage() }\n"),
        INTERNAL,
        Crate::test_library(
            "fixtures",
            &["internal"],
            "pub fn fixture() -> u32 { internal::handle(&internal::Request::Pixels(3)) }\n",
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unconstructed(&INTERNAL.at("Pixels(u32)", "Pixels")?, PIXELS),
            handling(&INTERNAL.at("Pixels(count)", "count")?, PIXELS),
        ])
    );
    Ok(())
}

#[test]
fn copying_a_value_of_a_variant_does_not_construct_it() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub enum Request {
    Damage,
    Pixels(u32),
}
impl Request {
    pub fn copied(&self) -> Self {
        match self {
            Self::Damage => Self::Damage,
            Self::Pixels(count) => Self::Pixels(*count),
        }
    }
}
pub fn damage() -> Request { Request::Damage.copied() }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> internal::Request { internal::damage() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unconstructed(&INTERNAL.at("Pixels(u32)", "Pixels")?, PIXELS),
            handling(&INTERNAL.at("Pixels(count)", "count")?, PIXELS),
        ])
    );
    Ok(())
}

#[test]
fn a_constant_value_constructs_only_the_variants_it_holds() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub enum Request {
    Damage,
    Pixels(u32),
}
const REQUESTS: &[Request] = &[Request::Damage];
pub fn handle(request: &Request) -> u32 {
    match request {
        Request::Damage => 1,
        Request::Pixels(count) => *count,
    }
}
pub fn handle_all() -> u32 { REQUESTS.iter().map(handle).sum() }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::handle_all() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unconstructed(&INTERNAL.at("Pixels(u32)", "Pixels")?, PIXELS),
            handling(&INTERNAL.at("Pixels(count)", "count")?, PIXELS),
        ])
    );
    Ok(())
}

#[test]
fn an_enum_that_a_derive_macro_generates_is_not_reported() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &["fields"],
        "#[derive(fields::Fields)]\npub struct Settings;\npub fn uncalled() -> u32 { 1 }\n",
    );
    let report = report_of(&[
        Crate::public_library("root", &["internal"], "pub use internal::Settings;\n"),
        INTERNAL,
        Crate::foreign_proc_macro(
            "fields",
            r#"use proc_macro::TokenStream;
#[proc_macro_derive(Fields)]
pub fn fields(_item: TokenStream) -> TokenStream {
    "enum DerivedField { Named, Unnamed } impl DerivedField { fn first() -> Self { DerivedField::Named } }"
        .parse()
        .unwrap_or_default()
}
"#,
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn uncalled", "pub")?,
            "internal::uncalled",
        )])
    );
    Ok(())
}

#[test]
fn naming_an_enum_in_the_type_arguments_of_a_function_constructs_none_of_its_variants()
-> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub enum Request {
    Damage,
    Pixels(u32),
}
pub fn handle(request: &Request) -> u32 {
    match request {
        Request::Damage => 1,
        Request::Pixels(count) => *count,
    }
}
pub fn queue() -> Vec<Request> {
    let mut requests = Vec::new();
    requests.push(Request::Damage);
    requests
}
pub fn handle_queue() -> u32 { queue().iter().map(handle).sum() }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::handle_queue() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unconstructed(&INTERNAL.at("Pixels(u32)", "Pixels")?, PIXELS),
            handling(&INTERNAL.at("Pixels(count)", "count")?, PIXELS),
        ])
    );
    Ok(())
}

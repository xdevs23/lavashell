// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, report_of, unreachable};

#[test]
fn a_constant_expression_in_a_type_is_evaluated_once_the_type_is_used() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub const fn width() -> usize { 4 }
pub const fn unused_width() -> usize { 8 }
pub struct Row { pub cells: [u8; width()] }
pub struct Unused { pub cells: [u8; unused_width()] }
pub fn first_cell(row: &Row) -> u8 { row.cells[0] }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u8 { internal::first_cell(&internal::Row { cells: [1, 2, 3, 4] }) }\n",
        ),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub const fn unused_width", "pub")?,
            "internal::unused_width",
        )])
    );
    Ok(())
}

#[test]
fn a_constant_matched_as_a_pattern_is_evaluated_at_compile_time() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "const fn limit() -> u32 { 3 }
const LIMIT: u32 = limit();
pub fn classify(value: u32) -> u32 {
    match value {
        LIMIT => 1,
        _ => 0,
    }
}
pub fn uncalled() -> u32 { 2 }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::classify(3) }\n",
        ),
        INTERNAL,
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
fn a_function_that_an_unnamed_constant_only_names_stays_unreachable() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn pointed_at() {}
pub fn returned_as_pointer() {}
pub fn captured() -> u32 { 2 }
pub const fn checked_width() -> usize { 4 }
const fn pointer() -> fn() { returned_as_pointer }
const _: () = { let _keep: fn() = pointed_at; };
const _: fn() = pointer();
const _: () = { let _later = || captured(); };
const _: () = assert!(checked_width() == 4);
pub fn run() -> u32 { 1 }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal"],
            "pub fn run() -> u32 { internal::run() }\n",
        ),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unreachable(
                &INTERNAL.at("pub fn pointed_at", "pub")?,
                "internal::pointed_at"
            ),
            unreachable(
                &INTERNAL.at("pub fn returned_as_pointer", "pub")?,
                "internal::returned_as_pointer",
            ),
            unreachable(
                &INTERNAL.at("pub fn captured", "pub")?,
                "internal::captured"
            ),
        ])
    );
    Ok(())
}

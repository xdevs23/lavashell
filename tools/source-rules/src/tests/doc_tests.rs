// SPDX-License-Identifier: GPL-3.0-only
use super::{Failure, findings_of};
use crate::crate_manifests::CrateRule;
use crate::doc_tests::doc_test_report;
use crate::findings::Rule;
use crate::metadata::{Workspace, Workspaces};

const WORKSPACE: &str = concat!(
    "[workspace]\n",
    "members = [\"plain\", \"moved\", \"skipping\", \"binary\", \"macros\"]\n",
    "resolver = \"3\"\n",
);

fn manifest(name: &str, tables: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{tables}")
}

#[test]
fn every_library_that_cargo_doc_tests_is_reported() -> Result<(), Failure> {
    let manifests = [
        manifest("plain", ""),
        manifest("moved", "[lib]\npath = \"src/root.rs\"\n"),
        manifest("skipping", "[lib]\ndoctest = false\n"),
        manifest("binary", "autolib = false\n"),
        manifest("macros", "[lib]\nproc-macro = true\n"),
    ];
    let files = [
        ("Cargo.toml", WORKSPACE),
        ("plain/Cargo.toml", &manifests[0]),
        ("plain/src/lib.rs", ""),
        ("moved/Cargo.toml", &manifests[1]),
        ("moved/src/root.rs", ""),
        ("skipping/Cargo.toml", &manifests[2]),
        ("skipping/src/lib.rs", ""),
        ("binary/Cargo.toml", &manifests[3]),
        ("binary/src/lib.rs", ""),
        ("binary/src/main.rs", ""),
        ("macros/Cargo.toml", &manifests[4]),
        ("macros/src/lib.rs", ""),
    ];
    let mut findings = findings_of(&files, |root| {
        Ok(doc_test_report(&Workspaces::read(
            &Workspace::read(root)?,
            &[],
        )?))
    })?;
    findings.sort_by(|first, second| first.0.cmp(&second.0));
    assert_eq!(
        findings,
        ["macros/Cargo.toml", "moved/Cargo.toml", "plain/Cargo.toml"].map(|path| (
            path.to_owned(),
            None,
            Rule::Crate(CrateRule::DocTestsEnabled)
        ))
    );
    Ok(())
}

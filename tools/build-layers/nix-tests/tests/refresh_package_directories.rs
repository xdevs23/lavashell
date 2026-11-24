// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_command_output::nix::NixEvaluator;
use lavashell_nix_tests::file_tree::write_files;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::repository::repository_root;
use serde::Serialize;
use std::fs;
use std::path::Path;

const EXPRESSION: &str = "nix/refresh-package-directories.nix";
const COPIED_EXPRESSIONS: [&str; 3] = [
    EXPRESSION,
    "nix/package-directories.nix",
    "nix/projection-contract.nix",
];
const TREE: &[(&str, &str)] = &[
    (
        "nix/projection-contract.json",
        "{\"packagedCrates\": {\"packaged\": \"tools/packaged\"}}",
    ),
    ("tools/packaged/Cargo.toml", ""),
    ("examples/runnable/Cargo.toml", ""),
    ("examples/runnable/src/main.rs", ""),
    ("examples/without-manifest/src/main.rs", ""),
    ("examples/without-main/Cargo.toml", ""),
];

#[derive(Serialize)]
struct TreeArguments<'tree> {
    root: &'tree Path,
}

#[test]
fn the_refresh_lists_the_runnable_examples_and_the_packaged_crates_by_name()
-> Result<(), FixtureError> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    write_files(root, TREE)?;
    let repository = repository_root()?;
    for expression in COPIED_EXPRESSIONS {
        let _bytes: u64 = fs::copy(repository.join(expression), root.join(expression))?;
    }
    let listed: Vec<String> = NixEvaluator::from_environment()?
        .evaluate(&root.join(EXPRESSION), &TreeArguments { root })?;
    assert_eq!(listed, ["tools/packaged", "examples/runnable"]);
    Ok(())
}

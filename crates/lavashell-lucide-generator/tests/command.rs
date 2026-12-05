// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const GENERATOR: &str = env!("CARGO_BIN_EXE_lavashell-lucide-generator");
const ICON: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" "#,
    r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" "#,
    r#"stroke-linejoin="round"><circle cx="12" cy="12" r="10" /></svg>"#,
);

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("the test cannot prepare or read its files")]
    Files(#[from] std::io::Error),
    #[error("the generated file is no Rust file")]
    Parse(#[from] syn::Error),
}

fn run(arguments: &[&std::ffi::OsStr]) -> Result<Output, Failure> {
    Ok(Command::new(GENERATOR).args(arguments).output()?)
}

fn entries(directory: &Path) -> Result<BTreeSet<OsString>, Failure> {
    Ok(fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<_, _>>()?)
}

fn icon_directory(directory: &Path) -> Result<PathBuf, Failure> {
    let icons = directory.join("icons");
    fs::create_dir(&icons)?;
    fs::write(icons.join("circle.svg"), ICON)?;
    Ok(icons)
}

fn generated_code(output: &Path) -> Result<syn::File, Failure> {
    Ok(syn::parse_file(&fs::read_to_string(output)?)?)
}

fn defines_circle(code: &syn::File) -> bool {
    code.items.iter().any(|item| {
        matches!(
            item,
            syn::Item::Static(item) if item.ident == "CIRCLE"
        )
    })
}

#[test]
fn the_command_writes_the_icons_of_a_directory_into_one_rust_file() -> Result<(), Failure> {
    let directory = tempfile::tempdir()?;
    let icons = icon_directory(directory.path())?;
    let output = directory.path().join("icons.rs");
    let run = run(&[icons.as_os_str(), output.as_os_str()])?;
    assert!(run.status.success(), "{run:?}");
    assert!(defines_circle(&generated_code(&output)?));
    Ok(())
}

#[test]
fn the_command_replaces_an_earlier_output_and_leaves_no_staging_file() -> Result<(), Failure> {
    let directory = tempfile::tempdir()?;
    let icons = icon_directory(directory.path())?;
    let output = directory.path().join("icons.rs");
    fs::write(&output, "stale")?;
    let run = run(&[icons.as_os_str(), output.as_os_str()])?;
    assert!(run.status.success(), "{run:?}");
    assert!(defines_circle(&generated_code(&output)?));
    assert_eq!(
        entries(directory.path())?,
        BTreeSet::from(["icons".into(), "icons.rs".into()])
    );
    Ok(())
}

#[test]
fn the_command_removes_its_staging_file_when_it_cannot_replace_the_output() -> Result<(), Failure> {
    let directory = tempfile::tempdir()?;
    let icons = icon_directory(directory.path())?;
    let output = directory.path().join("icons.rs");
    fs::create_dir(&output)?;
    let run = run(&[icons.as_os_str(), output.as_os_str()])?;
    assert_eq!(run.status.code(), Some(1), "{run:?}");
    assert!(!run.stderr.is_empty(), "{run:?}");
    assert_eq!(
        entries(directory.path())?,
        BTreeSet::from(["icons".into(), "icons.rs".into()])
    );
    assert!(entries(&output)?.is_empty());
    Ok(())
}

#[test]
fn the_command_fails_with_a_message_when_it_cannot_write_the_icons() -> Result<(), Failure> {
    let directory = tempfile::tempdir()?;
    let missing = directory.path().join("missing");
    for arguments in [
        vec![],
        vec![missing.as_os_str()],
        vec![missing.as_os_str(), missing.as_os_str()],
    ] {
        let run = run(&arguments)?;
        assert_eq!(run.status.code(), Some(1), "{arguments:?}");
        assert!(!run.stderr.is_empty(), "{arguments:?}");
    }
    Ok(())
}

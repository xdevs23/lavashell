// SPDX-License-Identifier: GPL-3.0-only
use super::{GenerateError, icons_code};
use std::fs;
use syn::{File, Item};
use tempfile::TempDir;

const ICON: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" "#,
    r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" "#,
    r#"stroke-linejoin="round"><path d="M2 2h4" /></svg>"#,
);

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("cannot set up the icons directory")]
    Setup(#[from] std::io::Error),
    #[error("cannot generate the code of the icons")]
    Generate(#[from] GenerateError),
    #[error("the code of the icons is no Rust file")]
    Parse(#[from] syn::Error),
}

fn icons(files: &[(&str, &str)]) -> Result<TempDir, std::io::Error> {
    let directory = tempfile::tempdir()?;
    for (name, contents) in files {
        fs::write(directory.path().join(name), contents)?;
    }
    Ok(directory)
}

fn static_names(directory: &TempDir) -> Result<Vec<String>, TestError> {
    let code: File = syn::parse2(icons_code(directory.path())?)?;
    Ok((code.items.iter())
        .filter_map(|item| match item {
            Item::Static(item) => Some(item.ident.to_string()),
            _ => None,
        })
        .collect())
}

#[test]
fn every_svg_file_becomes_a_static_named_after_the_file_in_sorted_order() -> Result<(), TestError> {
    let directory = icons(&[
        ("zoom-in.svg", ICON),
        ("arrow-up.svg", ICON),
        ("LICENSE", "not an icon"),
    ])?;
    assert_eq!(static_names(&directory)?, ["ARROW_UP", "ZOOM_IN"]);
    Ok(())
}

#[test]
fn an_icon_that_cannot_be_converted_or_named_is_an_error_that_names_the_file()
-> Result<(), TestError> {
    let broken = icons(&[("broken.svg", "<svg")])?;
    assert!(matches!(
        icons_code(broken.path()),
        Err(GenerateError::ConvertIcon { file, .. }) if file == broken.path().join("broken.svg")
    ));
    let unnamed = icons(&[("1-up.svg", ICON)])?;
    assert!(matches!(
        icons_code(unnamed.path()),
        Err(GenerateError::IconIdentifier { file }) if file == unnamed.path().join("1-up.svg")
    ));
    assert!(matches!(
        icons_code(&broken.path().join("missing")),
        Err(GenerateError::ListIcons { .. })
    ));
    Ok(())
}

#[test]
fn a_directory_without_svg_files_gives_no_icons() -> Result<(), TestError> {
    let directory = icons(&[("LICENSE", "not an icon")])?;
    assert_eq!(static_names(&directory)?, Vec::<String>::new());
    Ok(())
}

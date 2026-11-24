// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use tempfile::TempDir;
use toml::{Table, Value};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Registration(#[from] RegistrationError),
    #[error("the scan accepts crates that owe a registration")]
    MissingRegistrationAccepted,
}

struct TestCrate {
    name: &'static str,
    dependencies: &'static [&'static str],
    registers: bool,
}

const TOP: &str = "top";

fn table<'a>(entries: impl IntoIterator<Item = (&'a str, Value)>) -> Table {
    (entries.into_iter())
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn nested_table<'a>(entries: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Value::Table(table(entries))
}

fn write_manifest(directory: &Path, manifest: &Table) -> io::Result<()> {
    fs::create_dir_all(directory.join("src"))?;
    fs::write(manifest_of(directory), manifest.to_string())
}

fn workspace_with(crates: &[TestCrate]) -> io::Result<TempDir> {
    let root = TempDir::new()?;
    let members = (crates.iter()).map(|member| {
        (
            member.name,
            nested_table([("path", Value::from(member.name))]),
        )
    });
    write_manifest(
        root.path(),
        &table([(
            "workspace",
            nested_table([("dependencies", nested_table(members))]),
        )]),
    )?;
    for member in crates {
        let directory = root.path().join(member.name);
        let dependencies = (member.dependencies.iter())
            .map(|&dependency| (dependency, nested_table([("workspace", Value::from(true))])));
        write_manifest(
            &directory,
            &table([("dependencies", nested_table(dependencies))]),
        )?;
        if member.registers {
            fs::write(directory.join("src").join("register.rs"), "")?;
        }
    }
    Ok(root)
}

fn find_in(root: &TempDir) -> Result<Registrations, RegistrationError> {
    Registrations::find(&root.path().join(TOP))
}

fn registering_names(registrations: &Registrations) -> Vec<&str> {
    (registrations.registering_crates.iter())
        .map(|registering| registering.name.as_str())
        .collect()
}

#[test]
fn a_listed_crate_that_registers_gets_a_register_call() -> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["settings", "plain"],
            registers: false,
        },
        TestCrate {
            name: "settings",
            dependencies: &[],
            registers: true,
        },
        TestCrate {
            name: "plain",
            dependencies: &[],
            registers: false,
        },
    ])?;
    let registrations = find_in(&root)?;
    assert_eq!(registering_names(&registrations), ["settings"]);
    assert!(
        (registrations.register_all().to_string())
            .contains("settings :: register :: register (store) ;")
    );
    Ok(())
}

#[test]
fn the_register_call_of_an_optional_crate_compiles_only_with_a_feature_that_enables_it()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "settings",
            dependencies: &[],
            registers: true,
        },
        TestCrate {
            name: "fonts",
            dependencies: &[],
            registers: true,
        },
    ])?;
    let optional = || nested_table([("workspace", true.into()), ("optional", true.into())]);
    write_manifest(
        &root.path().join(TOP),
        &table([
            (
                "dependencies",
                nested_table([("settings", optional()), ("fonts", optional())]),
            ),
            (
                "features",
                nested_table([
                    ("desktop", Value::from(vec!["dep:settings"])),
                    ("handheld", Value::from(vec!["settings/touch"])),
                    ("tablet", Value::from(vec!["settings?/touch"])),
                ]),
            ),
        ]),
    )?;
    let register_all = find_in(&root)?.register_all().to_string();
    assert!(register_all.contains(
        "# [cfg (any (feature = \"desktop\" , feature = \"handheld\"))] settings :: register"
    ));
    assert!(register_all.contains("# [cfg (any (feature = \"fonts\"))] fonts :: register"));
    Ok(())
}

#[test]
fn every_listed_crate_whose_name_starts_with_a_used_crate_name_without_registering_appears_in_the_error()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["renderer", "renderer-first", "renderer-second"],
            registers: false,
        },
        TestCrate {
            name: "renderer",
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "renderer-first",
            dependencies: &["renderer"],
            registers: false,
        },
        TestCrate {
            name: "renderer-second",
            dependencies: &["renderer"],
            registers: false,
        },
    ])?;
    let Err(RegistrationError::RegistrationMissing { missing }) = find_in(&root) else {
        return Err(TestError::MissingRegistrationAccepted);
    };
    let named: Vec<(&str, &str)> = (missing.iter())
        .map(|missing| (missing.dependent.as_str(), missing.extended.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("renderer-first", "renderer"),
            ("renderer-second", "renderer")
        ]
    );
    Ok(())
}

#[test]
fn a_listed_crate_that_uses_a_registering_crate_under_another_name_does_not_have_to_register()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["renderer", "renderer-gpu", "renderers", "display"],
            registers: false,
        },
        TestCrate {
            name: "renderer",
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "renderer-gpu",
            dependencies: &["renderer"],
            registers: true,
        },
        TestCrate {
            name: "renderers",
            dependencies: &["renderer"],
            registers: false,
        },
        TestCrate {
            name: "display",
            dependencies: &["renderer-gpu"],
            registers: false,
        },
    ])?;
    assert_eq!(registering_names(&find_in(&root)?), ["renderer-gpu"]);
    Ok(())
}

#[test]
fn a_registering_crate_whose_extended_crate_is_not_listed_fails_and_shows_both()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["settings-source", "display"],
            registers: false,
        },
        TestCrate {
            name: "settings",
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "settings-source",
            dependencies: &["settings"],
            registers: true,
        },
        TestCrate {
            name: "display",
            dependencies: &["settings-source"],
            registers: true,
        },
    ])?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::ParentNotListed { child, parent, .. })
            if child == "settings-source" && parent == "settings"
    ));
    Ok(())
}

#[test]
fn a_registering_crate_registers_with_the_longest_crate_name_that_its_name_starts_with()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["desktop", "desktop-settings-portal"],
            registers: false,
        },
        TestCrate {
            name: "desktop",
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "desktop-settings",
            dependencies: &["desktop"],
            registers: true,
        },
        TestCrate {
            name: "desktop-settings-portal",
            dependencies: &["desktop", "desktop-settings"],
            registers: true,
        },
    ])?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::ParentNotListed { child, parent, .. })
            if child == "desktop-settings-portal" && parent == "desktop-settings"
    ));
    Ok(())
}

#[test]
fn a_dependency_taken_from_the_workspace_without_an_entry_there_fails() -> Result<(), TestError> {
    let root = workspace_with(&[TestCrate {
        name: TOP,
        dependencies: &["unlisted"],
        registers: false,
    }])?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::WorkspaceEntryMissing { dependency, .. }) if dependency == "unlisted"
    ));
    Ok(())
}

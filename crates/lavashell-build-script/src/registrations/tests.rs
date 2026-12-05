// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use tempfile::TempDir;
use test_configuration::Built;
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

fn built_for(target_os: &'static str, family: &'static str, features: &[&'static str]) -> Built {
    Built(BTreeMap::from([
        ("target_os", vec![target_os]),
        (family, vec![]),
        ("feature", features.to_vec()),
    ]))
}

fn linux() -> Built {
    built_for("linux", "unix", &[])
}

fn windows() -> Built {
    built_for("windows", "windows", &[])
}

fn registered_names<'a>(registrations: &'a Registrations, built: &Built) -> Vec<&'a str> {
    (registrations.registering_crates.iter())
        .filter(|registering| registering.is_built(built))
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
    assert_eq!(
        registrations.register_all(&linux()).to_string(),
        "fn register_all (store : & mut lavashell_store :: Store) { settings :: register :: register (store) ; }"
    );
    Ok(())
}

#[test]
fn the_script_watches_the_manifests_it_reads_and_the_register_file_or_source_directory_of_each_listed_crate()
-> Result<(), TestError> {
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
            dependencies: &["base"],
            registers: false,
        },
        TestCrate {
            name: "base",
            dependencies: &[],
            registers: false,
        },
    ])?;
    let path = |relative: &str| root.path().join(relative);
    assert_eq!(
        find_in(&root)?.inputs.0,
        BTreeSet::from([
            path("Cargo.toml"),
            path("top/Cargo.toml"),
            path("settings/Cargo.toml"),
            path("plain/Cargo.toml"),
            path("settings/src/register.rs"),
            path("plain/src"),
        ])
    );
    Ok(())
}

#[test]
fn an_optional_crate_is_registered_only_when_a_feature_that_enables_it_is_built()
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
    let registrations = find_in(&root)?;
    let registered =
        |features| registered_names(&registrations, &built_for("linux", "unix", features));
    assert_eq!(registered(&["desktop"]), ["settings"]);
    assert_eq!(registered(&["handheld", "fonts"]), ["fonts", "settings"]);
    assert_eq!(registered(&["tablet"]), Vec::<&str>::new());
    assert_eq!(registered(&[]), Vec::<&str>::new());
    Ok(())
}

fn workspace_with_fonts_for_targets(
    targets: impl IntoIterator<Item = (&'static str, &'static [&'static str])>,
) -> io::Result<TempDir> {
    let registering = |name| TestCrate {
        name,
        dependencies: &[],
        registers: true,
    };
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &[],
            registers: false,
        },
        registering("fonts"),
        registering("phone-fonts"),
        registering("desktop-fonts"),
    ])?;
    let listing = |names: &[&'static str]| {
        nested_table((names.iter()).map(|&name| (name, nested_table([("workspace", true.into())]))))
    };
    let targets = (targets.into_iter())
        .map(|(target, names)| (target, nested_table([("dependencies", listing(names))])));
    write_manifest(
        &root.path().join(TOP),
        &table([
            ("dependencies", listing(&["fonts"])),
            ("target", nested_table(targets)),
        ]),
    )?;
    Ok(root)
}

#[test]
fn a_crate_listed_only_for_targets_is_registered_only_when_one_of_those_targets_is_built()
-> Result<(), TestError> {
    let root = workspace_with_fonts_for_targets([
        (
            "cfg(target_os = \"android\")",
            &["fonts", "phone-fonts"][..],
        ),
        ("cfg(unix)", &["desktop-fonts", "phone-fonts"][..]),
    ])?;
    let registrations = find_in(&root)?;
    assert_eq!(
        registered_names(&registrations, &linux()),
        ["desktop-fonts", "fonts", "phone-fonts"]
    );
    assert_eq!(registered_names(&registrations, &windows()), ["fonts"]);
    assert!(
        !(registrations.register_all(&linux()).to_string()).contains("cfg"),
        "the conditions are decided while the build script runs"
    );
    Ok(())
}

#[test]
fn a_crate_listed_only_for_tests_is_not_registered() -> Result<(), TestError> {
    let root = workspace_with_fonts_for_targets([])?;
    let listing = |name| nested_table([(name, nested_table([("workspace", true.into())]))]);
    write_manifest(
        &root.path().join(TOP),
        &table([
            ("dependencies", listing("fonts")),
            (
                "target",
                nested_table([(
                    "cfg(unix)",
                    nested_table([("dev-dependencies", listing("desktop-fonts"))]),
                )]),
            ),
        ]),
    )?;
    let registrations = find_in(&root)?;
    assert_eq!(registering_names(&registrations), ["fonts"]);
    assert_eq!(registered_names(&registrations, &linux()), ["fonts"]);
    Ok(())
}

#[test]
fn a_crate_listed_for_a_target_and_for_tests_is_registered_only_for_that_target()
-> Result<(), TestError> {
    let root = workspace_with_fonts_for_targets([])?;
    let listing = |name| nested_table([(name, nested_table([("workspace", true.into())]))]);
    write_manifest(
        &root.path().join(TOP),
        &table([
            ("dependencies", listing("fonts")),
            (
                "target",
                nested_table([
                    (
                        "cfg(target_os = \"windows\")",
                        nested_table([("dependencies", listing("desktop-fonts"))]),
                    ),
                    (
                        "cfg(unix)",
                        nested_table([("dev-dependencies", listing("desktop-fonts"))]),
                    ),
                ]),
            ),
        ]),
    )?;
    let registrations = find_in(&root)?;
    assert_eq!(
        registered_names(&registrations, &windows()),
        ["desktop-fonts", "fonts"]
    );
    assert_eq!(registered_names(&registrations, &linux()), ["fonts"]);
    Ok(())
}

#[test]
fn a_registering_crate_listed_for_a_target_triple_fails_without_a_cfg_expression()
-> Result<(), TestError> {
    let root =
        workspace_with_fonts_for_targets([("x86_64-unknown-linux-gnu", &["phone-fonts"][..])])?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::TargetCfg { dependency, target, source: TargetCfgError::NotCfg, .. })
            if dependency == "phone-fonts" && target == "x86_64-unknown-linux-gnu"
    ));
    Ok(())
}

#[test]
fn a_target_key_that_is_not_valid_rust_fails_to_parse() -> Result<(), TestError> {
    let root = workspace_with_fonts_for_targets([("cfg(unix", &["phone-fonts"][..])])?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::TargetCfg { dependency, source: TargetCfgError::Parse(_), .. })
            if dependency == "phone-fonts"
    ));
    Ok(())
}

#[test]
fn an_optional_crate_listed_for_a_target_is_registered_only_with_its_feature_and_target()
-> Result<(), TestError> {
    let root = workspace_with_fonts_for_targets([])?;
    let optional = nested_table([("workspace", true.into()), ("optional", true.into())]);
    write_manifest(
        &root.path().join(TOP),
        &table([
            (
                "target",
                nested_table([(
                    "cfg(unix)",
                    nested_table([("dependencies", nested_table([("desktop-fonts", optional)]))]),
                )]),
            ),
            (
                "features",
                nested_table([("desktop", Value::from(vec!["dep:desktop-fonts"]))]),
            ),
        ]),
    )?;
    let registrations = find_in(&root)?;
    let registered = |target_os, family, features| {
        registered_names(&registrations, &built_for(target_os, family, features))
    };
    assert_eq!(registered("linux", "unix", &["desktop"]), ["desktop-fonts"]);
    assert_eq!(registered("linux", "unix", &[]), Vec::<&str>::new());
    assert_eq!(
        registered("windows", "windows", &["desktop"]),
        Vec::<&str>::new()
    );
    Ok(())
}

#[test]
fn a_child_listed_for_a_target_its_parent_is_not_listed_for_fails() -> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "fonts",
            dependencies: &[],
            registers: true,
        },
        TestCrate {
            name: "fonts-phone",
            dependencies: &["fonts"],
            registers: true,
        },
    ])?;
    let listing = |name: &str| {
        nested_table([(
            "dependencies",
            nested_table([(name, nested_table([("workspace", true.into())]))]),
        )])
    };
    let listing_phone_fonts_where_fonts_is_missing = table([(
        "target",
        nested_table([
            ("cfg(unix)", listing("fonts")),
            ("cfg(target_os = \"android\")", listing("fonts-phone")),
        ]),
    )]);
    write_manifest(
        &root.path().join(TOP),
        &listing_phone_fonts_where_fonts_is_missing,
    )?;
    assert!(matches!(
        find_in(&root),
        Err(RegistrationError::ParentNotListed { child, parent, .. })
            if child == "fonts-phone" && parent == "fonts"
    ));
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
            dependencies: &["renderer", STORE_CRATE],
            registers: false,
        },
        TestCrate {
            name: "renderer-second",
            dependencies: &["renderer", STORE_CRATE],
            registers: false,
        },
        TestCrate {
            name: STORE_CRATE,
            dependencies: &[],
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
fn a_listed_crate_whose_name_starts_with_a_used_crate_name_but_that_does_not_use_the_store_does_not_have_to_register()
-> Result<(), TestError> {
    let root = workspace_with(&[
        TestCrate {
            name: TOP,
            dependencies: &["renderer", "renderer-image"],
            registers: false,
        },
        TestCrate {
            name: "renderer",
            dependencies: &[],
            registers: false,
        },
        TestCrate {
            name: "renderer-image",
            dependencies: &["renderer"],
            registers: false,
        },
        TestCrate {
            name: STORE_CRATE,
            dependencies: &[],
            registers: false,
        },
    ])?;
    assert_eq!(registering_names(&find_in(&root)?), Vec::<&str>::new());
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

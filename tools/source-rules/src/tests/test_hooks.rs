// SPDX-License-Identifier: GPL-3.0-only
use super::{Failure, findings_of};
use crate::checks::parse_rust_files;
use crate::findings::Rule;
use crate::metadata::{Workspace, Workspaces};
use crate::repository_files::read_repository_files;
use crate::test_hooks::{TestConfiguration, TestHook, test_hook_report};

const WORKSPACE: &str = "[workspace]\nmembers = [\"core\", \"fixtures\"]\nresolver = \"3\"\n";

const FIXTURES: &str = concat!(
    "[package]\nname = \"fixtures\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n",
    "[package.metadata.lavashell]\nrole = \"test\"\n",
);

const FIXTURE_LIBRARY: &str = "#[cfg(test)]\npub fn probe() {}\npub const ON: bool = cfg!(test);\n";

fn core_manifest(tables: &str) -> String {
    format!("[package]\nname = \"core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n{tables}")
}

fn hooks(
    manifest: &str,
    files: &[(&str, &str)],
) -> Result<Vec<(String, Option<usize>, Rule)>, Failure> {
    let workspace_files = [
        ("Cargo.toml", WORKSPACE),
        ("core/Cargo.toml", manifest),
        ("fixtures/Cargo.toml", FIXTURES),
        ("fixtures/src/lib.rs", FIXTURE_LIBRARY),
    ];
    let files: Vec<(&str, &str)> = workspace_files
        .into_iter()
        .chain(files.iter().copied())
        .collect();
    workspace_hooks(&files)
}

fn workspace_hooks(files: &[(&str, &str)]) -> Result<Vec<(String, Option<usize>, Rule)>, Failure> {
    findings_of(files, |root| {
        let root_workspace = Workspace::read(root)?;
        let workspaces = Workspaces::read(&root_workspace, &[])?;
        test_hook_report(
            &workspaces,
            &parse_rust_files(&read_repository_files(root)?)?,
        )
    })
}

fn library_hooks(library: &str) -> Result<Vec<(Option<usize>, Rule)>, Failure> {
    Ok(hooks(&core_manifest(""), &[("core/src/lib.rs", library)])?
        .into_iter()
        .map(|(_, line, rule)| (line, rule))
        .collect())
}

fn condition() -> Rule {
    TestHook::Condition {
        configuration: TestConfiguration::Test,
    }
    .into()
}

fn doctest_condition() -> Rule {
    TestHook::Condition {
        configuration: TestConfiguration::Doctest,
    }
    .into()
}

fn feature_condition(feature: &str) -> Rule {
    TestHook::FeatureCondition {
        feature: feature.to_owned(),
    }
    .into()
}

#[test]
fn a_test_condition_on_a_method_field_variant_or_import_is_reported() -> Result<(), Failure> {
    let library = concat!(
        "#[cfg(test)]\nuse std::fmt;\n",
        "pub struct Surface {\n    #[cfg(test)]\n    pub probes: u32,\n}\n",
        "pub enum Request {\n    Damage,\n    #[cfg(test)]\n    Pixels,\n}\n",
        "impl Surface {\n    #[cfg(any(test, unix))]\n    pub fn len(&self) -> u32 { 0 }\n}\n",
        "#[cfg(test)]\nimpl Request {}\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(1), condition()),
            (Some(4), condition()),
            (Some(9), condition()),
            (Some(13), condition()),
            (Some(16), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_test_condition_on_a_statement_an_expression_or_a_match_arm_is_reported() -> Result<(), Failure>
{
    let library = concat!(
        "pub fn run(value: u32) -> u32 {\n",
        "    #[cfg(test)]\n    let value = value + 1;\n",
        "    let doubled = #[cfg(not(test))]\n    { value * 2 };\n",
        "    match doubled {\n        #[cfg(test)]\n        0 => 1,\n        other => other,\n    }\n",
        "}\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(2), condition()),
            (Some(4), condition()),
            (Some(7), condition())
        ]
    );
    Ok(())
}

#[test]
fn a_test_condition_in_cfg_macro_or_cfg_attr_is_reported_wherever_it_is_written()
-> Result<(), Failure> {
    let library = concat!(
        "pub fn run() -> bool {\n",
        "    if cfg!(test) {\n        return true;\n    }\n",
        "    assert!(cfg!(any(unix, test)));\n",
        "    false\n",
        "}\n",
        "#[cfg_attr(test, derive(Debug))]\npub struct Shown;\n",
        "#[cfg_attr(unix, cfg_attr(not(test), derive(Clone)))]\npub struct Copied;\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(2), condition()),
            (Some(5), condition()),
            (Some(8), condition()),
            (Some(10), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_test_condition_behind_a_macro_path_a_raw_identifier_or_doctest_is_reported()
-> Result<(), Failure> {
    let library = concat!(
        "pub fn run() -> bool {\n",
        "    std::cfg!(test)\n",
        "        || ::core::cfg!(test)\n",
        "        || cfg!(r#test)\n",
        "        || std::cfg!(doctest)\n",
        "}\n",
        "#[cfg(r#test)]\npub fn probe() {}\n",
        "#[cfg(doctest)]\npub struct ReadmeExamples;\n",
        "#[r#cfg_attr(any(r#doctest, unix), derive(Debug))]\npub struct Shown;\n",
        "macro_rules! hook {\n    () => {\n        std::cfg![test]\n    };\n}\n",
        "#[cfg(r#test)]\nmod unit_tests {\n    fn probe() -> bool { cfg!(test) }\n}\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(2), condition()),
            (Some(3), condition()),
            (Some(4), condition()),
            (Some(5), doctest_condition()),
            (Some(7), condition()),
            (Some(9), doctest_condition()),
            (Some(11), doctest_condition()),
            (Some(15), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_module_that_only_tests_compile_and_everything_inside_it_is_accepted() -> Result<(), Failure> {
    let library = concat!(
        "#[cfg(test)]\nmod tests;\n",
        "#[cfg(all(test, unix))]\nmod unix_tests {\n    #[cfg(test)]\n    fn probe() -> bool { cfg!(test) }\n}\n",
        "macro_rules! with_tests {\n    () => {\n        #[cfg(test)]\n        pub(crate) mod generated {}\n    };\n}\n",
    );
    let tests = "#[cfg(test)]\nfn helper() -> bool { cfg!(test) }\n";
    let found = hooks(
        &core_manifest(""),
        &[("core/src/lib.rs", library), ("core/src/tests.rs", tests)],
    )?;
    assert_eq!(found, []);
    Ok(())
}

#[test]
fn a_module_compiled_outside_tests_too_is_reported() -> Result<(), Failure> {
    let library = concat!(
        "#[cfg(not(test))]\nmod real {}\n",
        "#[cfg(any(test, unix))]\nmod shared {}\n",
        "#[cfg_attr(test, path = \"stand_in.rs\")]\nmod swapped {}\n",
        "macro_rules! hook {\n    () => {\n        #[cfg(test)]\n        fn probe() {}\n    };\n}\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(1), condition()),
            (Some(3), condition()),
            (Some(5), condition()),
            (Some(9), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_condition_on_a_test_feature_is_reported() -> Result<(), Failure> {
    let library = concat!(
        "#[cfg(feature = \"test-support\")]\npub fn probe() {}\n",
        "#[cfg(any(feature = \"testing\", feature = \"serde\"))]\npub fn shared() {}\n",
        "pub const STUBBED: bool = cfg!(feature = \"test_utils\");\n",
        "#[cfg(feature = \"serde\")]\npub fn serialize() {}\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(1), feature_condition("test-support")),
            (Some(3), feature_condition("testing")),
            (Some(5), feature_condition("test_utils")),
        ]
    );
    Ok(())
}

#[test]
fn a_test_feature_or_a_dependency_on_a_test_crate_of_a_non_test_crate_is_reported()
-> Result<(), Failure> {
    let manifest = core_manifest(concat!(
        "[features]\ntest-support = [\"dep:fixtures\"]\ntesting = []\n\n",
        "[dependencies]\nfixtures = { path = \"../fixtures\", optional = true }\n\n",
        "[target.'cfg(unix)'.build-dependencies]\nfixtures = { path = \"../fixtures\" }\n\n",
        "[dev-dependencies]\nfixtures = { path = \"../fixtures\" }\n",
    ));
    let found = hooks(&manifest, &[("core/src/lib.rs", "")])?;
    let rules: Vec<(&str, Rule)> = vec![
        (
            "core/Cargo.toml",
            TestHook::Feature {
                feature: "test-support".to_owned(),
            }
            .into(),
        ),
        (
            "core/Cargo.toml",
            TestHook::Feature {
                feature: "testing".to_owned(),
            }
            .into(),
        ),
        (
            "core/Cargo.toml",
            TestHook::Dependency {
                name: "fixtures".to_owned(),
            }
            .into(),
        ),
    ];
    assert_eq!(
        found,
        rules
            .into_iter()
            .map(|(path, rule)| (path.to_owned(), None, rule))
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn a_test_crate_and_the_integration_tests_of_a_non_test_crate_are_not_checked()
-> Result<(), Failure> {
    let found = hooks(
        &core_manifest("[dev-dependencies]\nfixtures = { path = \"../fixtures\" }\n"),
        &[
            ("core/src/lib.rs", ""),
            (
                "core/tests/round_trip.rs",
                "#[cfg(test)]\nfn helper() -> bool { cfg!(test) }\n",
            ),
        ],
    )?;
    assert_eq!(found, []);
    Ok(())
}

fn template_condition() -> Rule {
    TestHook::TemplateCondition.into()
}

#[test]
fn a_condition_that_a_macro_builds_from_its_input_is_reported() -> Result<(), Failure> {
    let library = concat!(
        "macro_rules! probe {\n    ($c:meta) => { #[cfg($c)] pub fn probe() {} };\n}\n",
        "probe!(test);\n",
        "macro_rules! shown {\n    ($c:tt) => { cfg!($c) };\n}\n",
        "macro_rules! derived {\n    ($c:meta) => { #[cfg_attr($c, derive(Debug))] pub struct Shown; };\n}\n",
        "macro_rules! spliced {\n    ($c:tt) => { #[cfg $c] pub fn spliced() {} };\n}\n",
        "macro_rules! named {\n    ($name:ident, $arguments:tt) => { #[$name(test)] #[$name $arguments] pub fn named() {} };\n}\n",
        "macro_rules! forward {\n    ($a:meta) => { #[$a] pub fn forwarded() {} };\n}\n",
        "forward!(cfg(test));\n",
        "macro_rules! documented {\n",
        "    ($(#[$attribute:meta])* $name:ident) => { $(#[$attribute])* #[$crate::marker] pub struct $name; };\n",
        "}\n",
        "documented!(#[derive(Debug)] Plain);\n",
    );
    assert_eq!(
        library_hooks(library)?,
        [
            (Some(2), template_condition()),
            (Some(6), template_condition()),
            (Some(9), template_condition()),
            (Some(12), template_condition()),
            (Some(15), template_condition()),
            (Some(20), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_test_hook_in_a_file_that_non_test_code_includes_is_reported() -> Result<(), Failure> {
    let library = concat!(
        "include!(\"hooks.rs\");\n",
        "pub mod flags {\n    include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/flags/probe.rs\"));\n}\n",
        "include!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n",
        "macro_rules! included {\n    ($file:literal) => { include!($file); };\n}\n",
        "#[cfg(test)]\nmod tests {\n    include!(\"fixture.rs\");\n}\n",
    );
    let found = hooks(
        &core_manifest(""),
        &[
            ("core/src/lib.rs", library),
            (
                "core/src/hooks.rs",
                "#[cfg(test)]\npub fn probe() {}\ninclude!(\"nested.rs\");\n",
            ),
            (
                "core/src/nested.rs",
                "pub const NESTED: bool = cfg!(test);\n",
            ),
            (
                "core/src/flags/probe.rs",
                "pub const PROBE: bool = cfg!(test);\n",
            ),
            ("core/src/fixture.rs", "#[cfg(test)]\nfn helper() {}\n"),
        ],
    )?;
    assert_eq!(
        found,
        [
            ("core/src/flags/probe.rs".to_owned(), Some(1), condition()),
            ("core/src/hooks.rs".to_owned(), Some(1), condition()),
            (
                "core/src/lib.rs".to_owned(),
                Some(7),
                TestHook::UnresolvedInclude.into()
            ),
            ("core/src/nested.rs".to_owned(), Some(1), condition()),
        ]
    );
    Ok(())
}

#[test]
fn a_dependency_table_conditioned_on_test_is_reported() -> Result<(), Failure> {
    let manifest = core_manifest(concat!(
        "[target.'cfg(test)'.dev-dependencies]\nfixtures = { path = \"../fixtures\" }\n\n",
        "[target.'cfg(any(unix, doctest))'.build-dependencies]\nfixtures = { path = \"../fixtures\" }\n\n",
        "[target.'cfg(not(target_os = \"android\"))'.dev-dependencies]\nfixtures = { path = \"../fixtures\" }\n\n",
        "[target.x86_64-unknown-linux-gnu.dev-dependencies]\nfixtures = { path = \"../fixtures\" }\n",
    ));
    let found = hooks(&manifest, &[("core/src/lib.rs", "")])?;
    let condition = |configuration| -> (String, Option<usize>, Rule) {
        (
            "core/Cargo.toml".to_owned(),
            None,
            TestHook::DependencyCondition {
                name: "fixtures".to_owned(),
                configuration,
            }
            .into(),
        )
    };
    assert_eq!(
        found,
        [
            (
                "core/Cargo.toml".to_owned(),
                None,
                TestHook::Dependency {
                    name: "fixtures".to_owned(),
                }
                .into()
            ),
            condition(TestConfiguration::Doctest),
            condition(TestConfiguration::Test),
        ]
    );
    Ok(())
}

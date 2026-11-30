// SPDX-License-Identifier: GPL-3.0-only
use super::{
    CARGO_WORKSPACES, Failure, ROOT_WORKSPACE_LISTING, crate_report_of_every_workspace, findings_of,
};
use crate::crate_manifests::CrateRule;
use crate::findings::Rule;

const WORKSPACE: &str = r#"
[workspace]
members = [
    "crates/lavashell-draw",
    "crates/lavashell-draw-backend",
    "crates/lavashell-draw-lens",
    "crates/lavashell-draw-fonts",
    "crates/lavashell-draw-fonts-system",
    "crates/lavashell-draw-fonts-substitution",
    "crates/middle",
    "crates/app",
]

[workspace.dependencies]
lavashell-draw = { path = "crates/lavashell-draw" }
lavashell-draw-backend = { path = "crates/lavashell-draw-backend" }
lavashell-draw-lens = { path = "crates/lavashell-draw-lens" }
lavashell-draw-fonts = { path = "crates/lavashell-draw-fonts" }
lavashell-draw-fonts-system = { path = "crates/lavashell-draw-fonts-system" }
lavashell-draw-fonts-substitution = { path = "crates/lavashell-draw-fonts-substitution" }
middle = { path = "crates/middle" }
app = { path = "crates/app" }
"#;

const LOCKFILE: &str = r#"
version = 4

[[package]]
name = "app"
version = "0.1.0"

[[package]]
name = "lavashell-draw"
version = "0.1.0"

[[package]]
name = "lavashell-draw-backend"
version = "0.1.0"

[[package]]
name = "lavashell-draw-fonts"
version = "0.1.0"

[[package]]
name = "lavashell-draw-fonts-substitution"
version = "0.1.0"

[[package]]
name = "lavashell-draw-fonts-system"
version = "0.1.0"

[[package]]
name = "lavashell-draw-lens"
version = "0.1.0"

[[package]]
name = "middle"
version = "0.1.0"
"#;

const PROVIDER: &str = "lavashell-draw-fonts-system.workspace = true\n";

const DRAW_CHILD: &str = "[dependencies]\nlavashell-draw.workspace = true\n";

fn manifest(name: &str, tables: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion.workspace = true\nedition.workspace = true\n\n\
         [lints]\nworkspace = true\n\n{tables}"
    )
}

fn findings(middle: &str) -> Result<Vec<(String, Rule)>, Failure> {
    let app_tables = format!("[dependencies]\nmiddle.workspace = true\n{PROVIDER}");
    let draw_fonts = manifest("lavashell-draw-fonts", "");
    let provider = manifest(
        "lavashell-draw-fonts-system",
        "[dependencies]\nlavashell-draw-fonts.workspace = true\n",
    );
    let substitution = manifest("lavashell-draw-fonts-substitution", "");
    let draw = manifest("lavashell-draw", "");
    let backend = manifest("lavashell-draw-backend", DRAW_CHILD);
    let lens = manifest(
        "lavashell-draw-lens",
        &format!("{DRAW_CHILD}\n[package.metadata.lavashell]\nkind = \"program\"\n"),
    );
    let middle = manifest("middle", middle);
    let app = manifest("app", &app_tables);
    Ok(findings_of(
        &[
            ("Cargo.toml", WORKSPACE),
            ("Cargo.lock", LOCKFILE),
            ("crates/lavashell-draw/Cargo.toml", &draw),
            ("crates/lavashell-draw-backend/Cargo.toml", &backend),
            (
                "crates/lavashell-draw-backend/src/register.rs",
                "pub fn register(store: &mut Store) {\n    register_backend(store);\n    register_program(store);\n}\n",
            ),
            ("crates/lavashell-draw-lens/Cargo.toml", &lens),
            (
                "crates/lavashell-draw-lens/src/register.rs",
                "pub fn register(store: &mut Store) {\n    register_program(store);\n}\n",
            ),
            ("crates/lavashell-draw-fonts/Cargo.toml", &draw_fonts),
            ("crates/lavashell-draw-fonts-system/Cargo.toml", &provider),
            ("crates/lavashell-draw-fonts-system/src/register.rs", ""),
            (
                "crates/lavashell-draw-fonts-substitution/Cargo.toml",
                &substitution,
            ),
            ("crates/middle/Cargo.toml", &middle),
            ("crates/app/Cargo.toml", &app),
            (CARGO_WORKSPACES, ROOT_WORKSPACE_LISTING),
        ],
        crate_report_of_every_workspace,
    )?
    .into_iter()
    .map(|(path, _, rule)| (path, rule))
    .collect())
}

#[test]
fn a_crate_below_the_top_crate_fails_with_a_draw_provider_in_its_dependencies()
-> Result<(), Failure> {
    let rule = Rule::Crate(CrateRule::DrawProviderBelowTop {
        provider: "lavashell-draw-fonts-system".to_owned(),
    });
    assert_eq!(
        findings(&format!("[target.'cfg(unix)'.dependencies]\n{PROVIDER}"))?,
        [("crates/middle/Cargo.toml".to_owned(), rule)]
    );
    Ok(())
}

#[test]
fn a_crate_below_the_top_crate_passes_with_a_draw_provider_in_its_dev_dependencies()
-> Result<(), Failure> {
    assert_eq!(findings(&format!("[dev-dependencies]\n{PROVIDER}"))?, []);
    Ok(())
}

#[test]
fn a_crate_below_the_top_crate_passes_with_a_crate_named_like_a_provider_that_registers_nothing()
-> Result<(), Failure> {
    assert_eq!(
        findings("[dependencies]\nlavashell-draw-fonts-substitution.workspace = true\n")?,
        []
    );
    Ok(())
}

#[test]
fn a_crate_below_the_top_crate_fails_with_a_draw_backend_in_its_dependencies() -> Result<(), Failure>
{
    let rule = Rule::Crate(CrateRule::DrawProviderBelowTop {
        provider: "lavashell-draw-backend".to_owned(),
    });
    assert_eq!(
        findings("[dependencies]\nlavashell-draw-backend.workspace = true\n")?,
        [("crates/middle/Cargo.toml".to_owned(), rule)]
    );
    Ok(())
}

#[test]
fn a_crate_below_the_top_crate_passes_with_a_program_crate_in_its_dependencies()
-> Result<(), Failure> {
    assert_eq!(
        findings("[dependencies]\nlavashell-draw-lens.workspace = true\n")?,
        []
    );
    Ok(())
}

// SPDX-License-Identifier: GPL-3.0-only
use super::{CrateKind, CrateRule, DependencyTable, LavashellMetadata, MemberManifest};
use crate::findings::Finding;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const DRAW_CRATE: &str = "lavashell-draw";
const DRAW_CRATE_PREFIX: &str = "lavashell-draw-";
const COMPOSING_CRATES: [&str; 2] = ["lavashell", "lavashell-test-platform"];
pub(super) fn draw_provider_findings(members: &[(PathBuf, MemberManifest)]) -> Vec<Finding> {
    let names: BTreeSet<&str> = (members.iter())
        .map(|(_, manifest)| manifest.package.name.as_str())
        .collect();
    let providers = (members.iter())
        .filter(|(_, manifest)| extends_draw_crate(&manifest.package.name, &names))
        .filter(|(path, manifest)| registers_a_provider(path, manifest))
        .map(|(_, manifest)| manifest.package.name.as_str())
        .collect::<BTreeSet<&str>>();
    let depended_on: BTreeSet<&str> = (members.iter())
        .flat_map(|(_, manifest)| listed_dependencies(manifest))
        .collect();
    (members.iter())
        .filter(|(_, manifest)| {
            let name = manifest.package.name.as_str();
            depended_on.contains(name) && !COMPOSING_CRATES.contains(&name)
        })
        .flat_map(|(path, manifest)| {
            (listed_dependencies(manifest))
                .filter(|dependency| providers.contains(dependency))
                .map(|provider| Finding {
                    path: path.clone(),
                    line: None,
                    rule: CrateRule::DrawProviderBelowTop {
                        provider: provider.to_owned(),
                    }
                    .into(),
                })
        })
        .collect()
}

fn listed_dependencies(manifest: &MemberManifest) -> impl Iterator<Item = &str> {
    (manifest.dependencies_in(&[DependencyTable::Dependencies])).map(|(_, name)| name)
}

fn registers_a_provider(manifest_path: &Path, manifest: &MemberManifest) -> bool {
    let program = matches!(
        manifest.package.metadata.lavashell,
        Some(LavashellMetadata {
            kind: CrateKind::Program
        })
    );
    !program
        && manifest_path
            .with_file_name("src")
            .join("register.rs")
            .is_file()
}

fn extends_draw_crate(name: &str, names: &BTreeSet<&str>) -> bool {
    (names.iter()).any(|parent| {
        (*parent == DRAW_CRATE || parent.starts_with(DRAW_CRATE_PREFIX))
            && (name.strip_prefix(parent)).is_some_and(|suffix| suffix.starts_with('-'))
    })
}

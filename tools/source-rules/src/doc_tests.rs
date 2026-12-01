// SPDX-License-Identifier: GPL-3.0-only
use crate::crate_manifests::CrateRule;
use crate::findings::{Finding, Report};
use crate::metadata::{Package, Workspaces};

pub fn doc_test_report(workspaces: &Workspaces<'_>) -> Report {
    let packages: Vec<&Package> = workspaces.packages().collect();
    Report {
        findings: (packages.iter())
            .filter(|package| package.runs_doc_tests())
            .map(|package| Finding {
                path: package.manifest_path.clone(),
                line: None,
                rule: CrateRule::DocTestsEnabled.into(),
            })
            .collect(),
        checked: packages.len(),
    }
}

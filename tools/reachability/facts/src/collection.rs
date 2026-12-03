// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub struct Collection {
    pub facts_directory: PathBuf,
    pub workspace_root: PathBuf,
    pub source_root: PathBuf,
    pub workspace_crates: BTreeSet<String>,
    pub public_libraries: BTreeSet<String>,
    pub test_packages: BTreeSet<String>,
    pub declared_features: Vec<PackageFeatures>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackageFeatures {
    pub package: String,
    pub manifest: PathBuf,
    pub features: Vec<String>,
}

impl Collection {
    pub const VARIABLE: &str = "LAVASHELL_REACHABILITY_COLLECTION";

    #[must_use]
    pub fn records(&self, package: &str) -> bool {
        !self.test_packages.contains(package)
    }

    #[must_use]
    pub fn is_public_library(&self, package: &str) -> bool {
        self.public_libraries.contains(package)
    }

    #[must_use]
    pub fn is_workspace_crate(&self, crate_name: &str) -> bool {
        self.workspace_crates.contains(crate_name)
    }
}

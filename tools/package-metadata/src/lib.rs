// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct PackageMetadata {
    lavashell: Option<LavashellMetadata>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LavashellMetadata {
    kind: Option<CrateKind>,
    role: Option<CrateRole>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CrateKind {
    Program,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CrateRole {
    Test,
    PublicLibrary,
}

impl PackageMetadata {
    #[must_use]
    pub fn kind(&self) -> Option<CrateKind> {
        self.lavashell.as_ref().and_then(|lavashell| lavashell.kind)
    }

    #[must_use]
    pub fn role(&self) -> Option<CrateRole> {
        self.lavashell.as_ref().and_then(|lavashell| lavashell.role)
    }

    #[must_use]
    pub fn is_test(&self) -> bool {
        self.role() == Some(CrateRole::Test)
    }
}

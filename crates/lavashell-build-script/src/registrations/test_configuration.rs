// SPDX-License-Identifier: GPL-3.0-only
use super::target_cfg::BuildConfiguration;
use std::collections::BTreeMap;

pub(super) struct Built(pub(super) BTreeMap<&'static str, Vec<&'static str>>);

impl BuildConfiguration for Built {
    fn values(&self, name: &str) -> Option<Vec<String>> {
        (self.0.get(name)).map(|values| values.iter().map(ToString::to_string).collect())
    }
}

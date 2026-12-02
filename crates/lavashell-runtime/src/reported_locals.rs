// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::local::{LocalKey, LocalReport};
use lavashell_core::preferences::{PreferenceOverrides, report_overrides};
use lavashell_core::view::View;
use std::collections::{HashMap, HashSet};

pub(crate) struct ReportedLocals {
    reported: HashMap<LocalKey, LocalReport>,
    overrides: HashMap<LocalKey, LocalReport>,
    unprovided: HashSet<LocalKey>,
}

impl ReportedLocals {
    pub fn new(overrides: &PreferenceOverrides) -> Self {
        Self {
            reported: HashMap::new(),
            overrides: report_overrides(overrides)
                .map(|report| (report.key(), report))
                .collect(),
            unprovided: HashSet::new(),
        }
    }

    pub fn change(&mut self, report: LocalReport) {
        let key = report.key();
        if self.overrides.contains_key(&key) {
            return;
        }
        let _earlier_report_of_the_local = self.reported.insert(key.clone(), report);
        let _already_unprovided = self.unprovided.insert(key);
    }

    pub fn provide_changed<'a>(&mut self, views: impl IntoIterator<Item = &'a View>) {
        if self.unprovided.is_empty() {
            return;
        }
        let Self {
            reported,
            unprovided,
            ..
        } = self;
        let changed: Vec<&LocalReport> = (unprovided.drain())
            .filter_map(|key| reported.get(&key))
            .collect();
        for view in views {
            for report in &changed {
                report.provide_to(view);
            }
        }
    }

    pub fn provide_all(&self, view: &View) {
        for report in self.overrides.values().chain(self.reported.values()) {
            report.provide_to(view);
        }
    }
}

#[cfg(test)]
mod tests;

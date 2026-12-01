// SPDX-License-Identifier: GPL-3.0-only
use super::{HostLocal, LocalReport, Roots};
use crate::view::View;
use std::cell::RefCell;
use std::rc::Weak;

#[derive(Clone, Debug, PartialEq)]
pub enum Reported<T> {
    Value(T),
    Withdrawn,
    OtherLocal,
}

#[must_use]
pub fn read_report<T: Clone + PartialEq + 'static>(
    report: &LocalReport,
    local: &'static HostLocal<T>,
) -> Reported<T> {
    if report.key() != local.key() {
        return Reported::OtherLocal;
    }
    let view = View::new(crate::platform::fixture::facts(), |_| {});
    report.provide_to(&view);
    view.provided(local)
        .map_or(Reported::Withdrawn, Reported::Value)
}

pub struct RootsWatch(Weak<RefCell<Roots>>);

impl RootsWatch {
    pub(super) fn new(roots: Weak<RefCell<Roots>>) -> Self {
        Self(roots)
    }

    #[must_use]
    pub fn freed(&self) -> bool {
        self.0.strong_count() == 0
    }
}

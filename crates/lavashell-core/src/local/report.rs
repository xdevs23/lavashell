// SPDX-License-Identifier: GPL-3.0-only
use super::{HostLocal, LocalKey};
use crate::view::View;
use std::fmt;

#[derive(Debug)]
pub struct LocalReport(Box<dyn ReportedValue>);

impl LocalReport {
    pub fn value<T: Clone + PartialEq + fmt::Debug + Send + 'static>(
        local: &'static HostLocal<T>,
        value: T,
    ) -> Self {
        let value = Some(value).filter(|value| local.counts_as_reported(value));
        Self(Box::new(LocalValue { local, value }))
    }

    pub fn withdrawn<T: Clone + PartialEq + fmt::Debug + Send + 'static>(
        local: &'static HostLocal<T>,
    ) -> Self {
        Self(Box::new(LocalValue { local, value: None }))
    }

    #[must_use]
    pub fn key(&self) -> LocalKey {
        self.0.key()
    }

    pub fn provide_to(&self, view: &View) {
        self.0.provide_to(view);
    }
}

trait ReportedValue: Send + fmt::Debug {
    fn key(&self) -> LocalKey;
    fn provide_to(&self, view: &View);
}

struct LocalValue<T: 'static> {
    local: &'static HostLocal<T>,
    value: Option<T>,
}

impl<T: Clone + PartialEq + fmt::Debug + Send + 'static> ReportedValue for LocalValue<T> {
    fn key(&self) -> LocalKey {
        self.local.key()
    }

    fn provide_to(&self, view: &View) {
        match &self.value {
            Some(value) => view.provide(self.local, value.clone()),
            None => view.withdraw(self.local),
        }
    }
}

impl<T: fmt::Debug + 'static> fmt::Debug for LocalValue<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalValue")
            .field("local", &self.local.key())
            .field("value", &self.value)
            .finish()
    }
}

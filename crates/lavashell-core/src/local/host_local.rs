// SPDX-License-Identifier: GPL-3.0-only
use super::{Local, LocalKey};
use crate::platform::PlatformFacts;
use std::ops::Deref;

pub struct HostLocal<T> {
    local: Local<T>,
    unreported: Option<fn(&T) -> bool>,
}

impl<T> HostLocal<T> {
    pub const fn new(default: fn() -> T) -> Self {
        Self::reading(Local::new(default))
    }

    pub const fn platform(read: fn(&PlatformFacts) -> T) -> Self {
        Self::reading(Local::platform(read))
    }

    const fn reading(local: Local<T>) -> Self {
        Self {
            local,
            unreported: None,
        }
    }

    #[must_use]
    pub const fn unreported_when(self, unreported: fn(&T) -> bool) -> Self {
        Self {
            unreported: Some(unreported),
            ..self
        }
    }

    pub(super) fn counts_as_reported(&self, value: &T) -> bool {
        self.unreported.is_none_or(|unreported| !unreported(value))
    }
}

impl<T: 'static> HostLocal<T> {
    pub(crate) fn key(&'static self) -> LocalKey {
        self.local.key()
    }
}

impl<T> Deref for HostLocal<T> {
    type Target = Local<T>;

    fn deref(&self) -> &Local<T> {
        &self.local
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::Closed;
use std::sync::Arc;

pub struct Outlet<U> {
    push: Arc<dyn Fn(U) -> Result<(), Closed> + Send + Sync>,
}

impl<U> Outlet<U> {
    pub fn new(push: impl Fn(U) -> Result<(), Closed> + Send + Sync + 'static) -> Self {
        Self {
            push: Arc::new(push),
        }
    }

    pub fn push(&self, item: U) -> Result<(), Closed> {
        (self.push)(item)
    }
}

impl<U> Clone for Outlet<U> {
    fn clone(&self) -> Self {
        Self {
            push: Arc::clone(&self.push),
        }
    }
}

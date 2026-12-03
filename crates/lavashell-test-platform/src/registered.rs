// SPDX-License-Identifier: GPL-3.0-only
use lavashell_store::Store;

include!(concat!(env!("OUT_DIR"), "/registrations.rs"));

#[must_use]
pub fn registered_store() -> Store {
    let mut store = Store::default();
    register_all(&mut store);
    store
}

#[cfg(test)]
mod tests;

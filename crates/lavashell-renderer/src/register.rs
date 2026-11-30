// SPDX-License-Identifier: GPL-3.0-only
use crate::effect_registry::register_backdrop;
use lavashell_store::Store;

pub fn register(registered: &mut Store) {
    register_backdrop(registered);
}

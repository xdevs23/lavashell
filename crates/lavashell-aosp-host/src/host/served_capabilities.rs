// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use lavashell_platform::Capability;
use std::collections::BTreeSet;

pub(crate) struct ServedCapability(pub(crate) Capability);

inventory::collect!(ServedCapability);

pub(crate) fn served_capabilities() -> BTreeSet<Capability> {
    (inventory::iter::<ServedCapability>.into_iter())
        .map(|served| served.0)
        .collect()
}

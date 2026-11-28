// SPDX-License-Identifier: GPL-3.0-only
use crate::{REFERENCE_BACKEND_NAME, ReferenceBackend, ReferencePrecision};
use lavashell_draw::{HostTarget, register_backend};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    register_backend::<HostTarget>(
        store,
        REFERENCE_BACKEND_NAME,
        ContenderRank::Fallback,
        Arc::new(|_offered| {
            ProbeOutcome::Ready(Box::new(ReferenceBackend::new(
                ReferencePrecision::ExactF64,
            )))
        }),
    );
}

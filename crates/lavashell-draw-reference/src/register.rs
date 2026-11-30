// SPDX-License-Identifier: GPL-3.0-only
use crate::{REFERENCE_BACKEND_NAME, ReferenceBackend, ReferencePrecision};
use lavashell_draw::{CanvasBackend, HostTarget, ProgramLayer, register_backend};
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    register_backend::<dyn CanvasBackend<HostTarget>>(
        store,
        REFERENCE_BACKEND_NAME,
        ContenderRank::Fallback,
        Arc::new(|registered, _offered| {
            let programs = registered
                .get::<ProgramLayer>()
                .cloned()
                .unwrap_or_default();
            ProbeOutcome::Ready(Box::new(ReferenceBackend::with_programs(
                ReferencePrecision::ExactF64,
                programs,
            )))
        }),
    );
}

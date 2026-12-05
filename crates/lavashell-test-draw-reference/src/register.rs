// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    HostTarget, REFERENCE_BACKEND_NAME, ReferenceBackend, ReferencePrecision, ReferencePrograms,
};
use lavashell_draw::{CanvasBackend, DrawError, register_backend};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_store::{ContenderRank, ProbeOutcome, Store};
use std::sync::Arc;

pub fn register(store: &mut Store) {
    register_backend::<dyn CanvasBackend<HostTarget>>(
        store,
        REFERENCE_BACKEND_NAME,
        ContenderRank::Standard,
        Arc::new(
            |registered, _offered| match ReferencePrograms::registered_in(registered) {
                Ok(programs) => ProbeOutcome::Ready(Box::new(ReferenceBackend::with_programs(
                    ReferencePrecision::ExactF64,
                    programs,
                ))),
                Err(failure) => ProbeOutcome::Failed(DrawError::BackendFailed {
                    backend: REFERENCE_BACKEND_NAME,
                    failure: ErasedFailure::of(failure),
                }),
            },
        ),
    );
}

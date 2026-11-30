// SPDX-License-Identifier: GPL-3.0-only
use crate::bridge::BridgeError;
use lavashell_core::prelude::{SourceFilter, SourceFilterId};
use lavashell_draw::{DrawError, LayerProgramCall, Program, ProgramCall, ProgramLayer, ReadsLayer};
use lavashell_store::Store;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

type FilterDecoder = Arc<dyn Fn(&[f64]) -> Result<LayerProgramCall, DrawError> + Send + Sync>;

#[derive(Clone)]
struct FilterRegistration {
    decode: FilterDecoder,
    program_registered: fn(&ProgramLayer) -> bool,
}

#[derive(Clone, Default)]
pub(crate) struct SourceFilters {
    registrations: HashMap<SourceFilterId, FilterRegistration>,
    registered_twice: Vec<SourceFilterId>,
}

impl SourceFilters {
    pub fn registered_in(registered: &Store) -> Result<Self, crate::Error> {
        let stored = registered.get::<Self>().cloned().unwrap_or_default();
        if let Some(&id) = stored.registered_twice.first() {
            return Err(crate::Error::DuplicateSourceFilter(id));
        }
        let program_registered = |registration: &FilterRegistration| {
            (registered.get::<ProgramLayer>())
                .is_some_and(|programs| (registration.program_registered)(programs))
        };
        Ok(Self {
            registrations: (stored.registrations.into_iter())
                .filter(|(_, registration)| program_registered(registration))
                .collect(),
            registered_twice: Vec::new(),
        })
    }

    pub fn program_call(&self, filter: &SourceFilter) -> Result<LayerProgramCall, BridgeError> {
        let registration = (self.registrations.get(&filter.id))
            .ok_or(BridgeError::UnregisteredSourceFilter(filter.id))?;
        Ok((registration.decode)(&filter.parameters)?)
    }
}

pub fn register_source_filter<P: Program<Reads = ReadsLayer>>(
    registered: &mut Store,
    id: SourceFilterId,
    decode: fn(&[f64]) -> Result<P::Parameters, DrawError>,
) {
    registered.layer(
        |filters: &mut SourceFilters| match filters.registrations.entry(id) {
            Entry::Occupied(_) => filters.registered_twice.push(id),
            Entry::Vacant(slot) => {
                let _registered_decoder_is_not_needed = slot.insert(FilterRegistration {
                    decode: Arc::new(move |parameters| {
                        Ok(ProgramCall::<P>::new(decode(parameters)?, [], ReadsLayer).into())
                    }),
                    program_registered: ProgramLayer::contains::<P>,
                });
            }
        },
    );
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{Program, ProgramLayer};
use lavashell_store::Store;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::Hash;

#[derive(Clone)]
struct Registration<Decoder> {
    decode: Decoder,
    program_registered: fn(&ProgramLayer) -> bool,
}

#[derive(Clone)]
pub(crate) struct ProgramRegistrations<Id, Decoder> {
    registrations: HashMap<Id, Registration<Decoder>>,
    registered_twice: Vec<Id>,
}

impl<Id, Decoder> Default for ProgramRegistrations<Id, Decoder> {
    fn default() -> Self {
        Self {
            registrations: HashMap::new(),
            registered_twice: Vec::new(),
        }
    }
}

impl<Id, Decoder> ProgramRegistrations<Id, Decoder>
where
    Id: Copy + Eq + Hash + Send + Sync + 'static,
    Decoder: Clone + Send + Sync + 'static,
{
    pub fn register<P: Program>(registered: &mut Store, id: Id, decode: Decoder) {
        registered.layer(
            |registrations: &mut Self| match registrations.registrations.entry(id) {
                Entry::Occupied(_) => registrations.registered_twice.push(id),
                Entry::Vacant(slot) => {
                    let _registered_decoder_is_not_needed = slot.insert(Registration {
                        decode,
                        program_registered: ProgramLayer::contains::<P>,
                    });
                }
            },
        );
    }

    pub fn registered_in(registered: &Store) -> Result<Self, Id> {
        let stored = registered.get::<Self>().cloned().unwrap_or_default();
        if let Some(&id) = stored.registered_twice.first() {
            return Err(id);
        }
        let program_registered = |registration: &Registration<Decoder>| {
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

    pub fn decoder(&self, id: Id) -> Option<&Decoder> {
        (self.registrations.get(&id)).map(|registration| &registration.decode)
    }
}

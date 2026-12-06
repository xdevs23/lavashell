// SPDX-License-Identifier: GPL-3.0-only

mod deserializer;
mod enum_tags;
mod number_domain;
mod refusal;
mod registry;
mod serializer;

use deserializer::WireSeed;
use serde::{Deserialize, Serialize, de, ser};
use serializer::WireValue;
use std::cell::Cell;
use std::marker::PhantomData;

pub use number_domain::NumberDomain;
pub use refusal::{RefusedNumber, WireRefusal};

pub(crate) fn encode(
    value: &impl Serialize,
    mut reused_buffer: Vec<u8>,
) -> Result<Vec<u8>, WireEncodeError> {
    reused_buffer.clear();
    let refusal = Cell::new(None);
    let wire = WireValue {
        value,
        context: WireContext::outermost(&refusal),
    };
    postcard::to_extend(&wire, reused_buffer).map_err(|error| {
        refusal
            .get()
            .map_or(WireEncodeError::Encode(error), WireEncodeError::Refused)
    })
}

pub(crate) fn decode<'bytes, T: Deserialize<'bytes>>(
    bytes: &'bytes [u8],
) -> Result<(T, &'bytes [u8]), WireDecodeError> {
    let refusal = Cell::new(None);
    let mut deserializer = postcard::Deserializer::from_bytes(bytes);
    let seed = WireSeed {
        seed: PhantomData::<T>,
        context: WireContext::outermost(&refusal),
    };
    let decoded = de::DeserializeSeed::deserialize(seed, &mut deserializer).map_err(|error| {
        refusal
            .get()
            .map_or(WireDecodeError::Decode(error), WireDecodeError::Refused)
    })?;
    let trailing = deserializer.finalize().map_err(WireDecodeError::Decode)?;
    Ok((decoded, trailing))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireEncodeError {
    #[error("cannot encode the value")]
    Encode(#[source] postcard::Error),
    #[error(transparent)]
    Refused(WireRefusal),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireDecodeError {
    #[error("cannot decode the value")]
    Decode(#[source] postcard::Error),
    #[error(transparent)]
    Refused(WireRefusal),
}

#[derive(Clone, Copy)]
struct WireContext<'refusal> {
    domain: NumberDomain,
    refusal: &'refusal Cell<Option<WireRefusal>>,
}

impl<'refusal> WireContext<'refusal> {
    const fn outermost(refusal: &'refusal Cell<Option<WireRefusal>>) -> Self {
        Self {
            domain: NumberDomain::Finite,
            refusal,
        }
    }

    fn inside_struct(self, name: &str) -> Self {
        Self {
            domain: self.domain.inside_struct(name),
            ..self
        }
    }

    fn admit(self, number: f64) -> Result<(), WireRefusal> {
        if self.domain.admits(number) {
            Ok(())
        } else {
            Err(WireRefusal::NumberOutside {
                number: RefusedNumber(number),
                domain: self.domain,
            })
        }
    }

    fn refuse_encoding<E: ser::Error>(self, refusal: WireRefusal) -> E {
        self.refusal.set(Some(refusal));
        E::custom(refusal)
    }

    fn refuse_decoding<E: de::Error>(self, refusal: WireRefusal) -> E {
        self.refusal.set(Some(refusal));
        E::custom(refusal)
    }
}

#[cfg(test)]
mod tests;

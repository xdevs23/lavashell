// SPDX-License-Identifier: GPL-3.0-only

use super::WireRefusal;
use serde::Deserialize;
use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, SeqAccess, VariantAccess,
    Visitor,
};
use std::collections::BTreeMap;
use std::fmt;

const NESTING: usize = 40;

#[derive(Debug)]
pub(super) struct TraceStop(String);

impl fmt::Display for TraceStop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TraceStop {}

impl de::Error for TraceStop {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

const ROUNDS: usize = 100_000;

const NON_ZERO_BYTE: u8 = 1;
const PRINTABLE_TAG_BYTE: u8 = b'a';
const TRACED_BYTES: [u8; 2] = [NON_ZERO_BYTE, PRINTABLE_TAG_BYTE];

#[derive(Default)]
pub(super) struct StreamTrace {
    visits: BTreeMap<&'static str, ReachedEnum>,
    reached: BTreeMap<&'static str, &'static [&'static str]>,
    refused: Vec<WireRefusal>,
}

struct ReachedEnum {
    variants: &'static [&'static str],
    visits: usize,
}

impl StreamTrace {
    pub(super) fn trace_from<T: for<'de> Deserialize<'de>>(&mut self) {
        for byte in TRACED_BYTES {
            self.trace_with_byte::<T>(byte);
        }
    }

    fn trace_with_byte<T: for<'de> Deserialize<'de>>(&mut self, byte: u8) {
        self.visits.clear();
        let mut traced_whole = false;
        let mut rounds = 0;
        while rounds < ROUNDS && !(traced_whole && self.unchosen().is_empty()) {
            traced_whole |= T::deserialize(Tracer {
                reached: self,
                nesting: 0,
                byte,
            })
            .is_ok();
            rounds += 1;
        }
        let traced = std::any::type_name::<T>();
        assert!(
            traced_whole,
            "tracing {traced} with byte {byte} never reads back a whole value"
        );
        assert_eq!(
            self.unchosen(),
            Vec::<&str>::new(),
            "tracing {traced} with byte {byte} never chooses every variant of these enums"
        );
        let Self {
            visits, reached, ..
        } = self;
        reached.extend(
            visits
                .iter()
                .map(|(&name, enum_visits)| (name, enum_visits.variants)),
        );
    }

    pub(super) fn refused(&self) -> &[WireRefusal] {
        &self.refused
    }

    pub(super) fn into_variants(self) -> BTreeMap<&'static str, &'static [&'static str]> {
        self.reached
    }

    fn unchosen(&self) -> Vec<&'static str> {
        (self.visits.iter())
            .filter(|(_, reached)| reached.visits < reached.variants.len())
            .map(|(name, _)| *name)
            .collect()
    }

    fn choose(&mut self, name: &'static str, variants: &'static [&'static str]) -> &'static str {
        let reached = self.visits.entry(name).or_insert(ReachedEnum {
            variants,
            visits: 0,
        });
        let chosen = reached.variants[reached.visits % reached.variants.len()];
        reached.visits += 1;
        chosen
    }
}

struct Tracer<'reached> {
    reached: &'reached mut StreamTrace,
    nesting: usize,
    byte: u8,
}

impl Tracer<'_> {
    fn nested(&mut self) -> Result<Tracer<'_>, TraceStop> {
        if self.nesting >= NESTING {
            return Err(TraceStop("the type nests too deep to trace".to_owned()));
        }
        Ok(Tracer {
            reached: self.reached,
            nesting: self.nesting + 1,
            byte: self.byte,
        })
    }

    fn reaches_further(&self) -> bool {
        self.nesting < NESTING
    }

    fn refuse(self, refusal: WireRefusal) -> TraceStop {
        self.reached.refused.push(refusal);
        TraceStop(refusal.to_string())
    }
}

impl<'de> Deserializer<'de> for Tracer<'_> {
    type Error = TraceStop;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_unit()
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_bool(true)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_i8(1)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_i16(1)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_i32(1)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_i64(1)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_u8(self.byte)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_u16(1)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_u32(1)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_u64(1)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_f32(1.0)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_f64(1.0)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_char('a')
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_str("a")
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_str("a")
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_bytes(&[1])
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_bytes(&[1])
    }

    fn deserialize_option<V: Visitor<'de>>(mut self, visitor: V) -> Result<V::Value, TraceStop> {
        if self.reaches_further() {
            visitor.visit_some(self.nested()?)
        } else {
            visitor.visit_none()
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        mut self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        visitor.visit_newtype_struct(self.nested()?)
    }

    fn deserialize_seq<V: Visitor<'de>>(mut self, visitor: V) -> Result<V::Value, TraceStop> {
        let count = usize::from(self.reaches_further());
        visitor.visit_seq(Elements {
            tracer: self.nested()?,
            remaining: count,
        })
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        mut self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        visitor.visit_seq(Elements {
            tracer: self.nested()?,
            remaining: length,
        })
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _length: usize,
        _visitor: V,
    ) -> Result<V::Value, TraceStop> {
        Err(self.refuse(WireRefusal::TupleStructWithoutWireFormat { struct_name: name }))
    }

    fn deserialize_map<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, TraceStop> {
        Err(self.refuse(WireRefusal::MapWithoutWireFormat))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        self.deserialize_tuple(fields.len(), visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        mut self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        let variant = self.reached.choose(name, variants);
        visitor.visit_enum(ChosenVariant {
            tracer: self.nested()?,
            variant,
        })
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_u64(0)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceStop> {
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        false
    }
}

struct Elements<'reached> {
    tracer: Tracer<'reached>,
    remaining: usize,
}

impl<'de> SeqAccess<'de> for Elements<'_> {
    type Error = TraceStop;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, TraceStop> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        seed.deserialize(self.tracer.nested()?).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.remaining)
    }
}

struct ChosenVariant<'reached> {
    tracer: Tracer<'reached>,
    variant: &'static str,
}

impl<'de, 'reached> EnumAccess<'de> for ChosenVariant<'reached> {
    type Error = TraceStop;
    type Variant = Tracer<'reached>;

    fn variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<(T::Value, Tracer<'reached>), TraceStop> {
        let name: de::value::StrDeserializer<'_, TraceStop> = self.variant.into_deserializer();
        Ok((seed.deserialize(name)?, self.tracer))
    }
}

impl<'de> VariantAccess<'de> for Tracer<'_> {
    type Error = TraceStop;

    fn unit_variant(self) -> Result<(), TraceStop> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        mut self,
        seed: T,
    ) -> Result<T::Value, TraceStop> {
        seed.deserialize(self.nested()?)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        self.deserialize_tuple(length, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceStop> {
        self.deserialize_tuple(fields.len(), visitor)
    }
}

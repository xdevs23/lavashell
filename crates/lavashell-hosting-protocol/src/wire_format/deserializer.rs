// SPDX-License-Identifier: GPL-3.0-only

use super::enum_tags::EnumTags;
use super::{WireContext, WireRefusal};
use serde::Deserialize;
use serde::de::{
    DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, SeqAccess, VariantAccess, Visitor,
};
use std::fmt;
use std::marker::PhantomData;

pub(super) struct WireSeed<'refusal, T> {
    pub(super) seed: T,
    pub(super) context: WireContext<'refusal>,
}

impl<'de, T: DeserializeSeed<'de>> DeserializeSeed<'de> for WireSeed<'_, T> {
    type Value = T::Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<T::Value, D::Error> {
        self.seed.deserialize(WireDeserializer {
            inner: deserializer,
            context: self.context,
        })
    }
}

struct WireDeserializer<'refusal, D> {
    inner: D,
    context: WireContext<'refusal>,
}

impl<'refusal, D> WireDeserializer<'refusal, D> {
    fn visitor<V>(&self, visitor: V) -> WireVisitor<'refusal, V> {
        WireVisitor {
            visitor,
            context: self.context,
            tags: None,
        }
    }
}

macro_rules! forward_deserialize {
    ($($method:ident),* $(,)?) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
            let visitor = self.visitor(visitor);
            self.inner.$method(visitor)
        }
    )*};
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for WireDeserializer<'_, D> {
    type Error = D::Error;

    forward_deserialize! {
        deserialize_any,
        deserialize_bool,
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_i128,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_u128,
        deserialize_f32,
        deserialize_f64,
        deserialize_char,
        deserialize_str,
        deserialize_string,
        deserialize_bytes,
        deserialize_byte_buf,
        deserialize_option,
        deserialize_unit,
        deserialize_seq,
        deserialize_identifier,
        deserialize_ignored_any,
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        let visitor = self.visitor(visitor);
        self.inner.deserialize_unit_struct(name, visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        let visitor = WireVisitor {
            visitor,
            context: self.context.inside_struct(name),
            tags: None,
        };
        self.inner.deserialize_newtype_struct(name, visitor)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        let visitor = self.visitor(visitor);
        self.inner.deserialize_tuple(length, visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _length: usize,
        _visitor: V,
    ) -> Result<V::Value, D::Error> {
        Err(self
            .context
            .refuse_decoding(WireRefusal::TupleStructWithoutWireFormat { struct_name: name }))
    }

    fn deserialize_map<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, D::Error> {
        Err(self
            .context
            .refuse_decoding(WireRefusal::MapWithoutWireFormat))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        let visitor = WireVisitor {
            visitor,
            context: self.context.inside_struct(name),
            tags: None,
        };
        self.inner.deserialize_struct(name, fields, visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        let tags =
            EnumTags::of_enum(name).map_err(|refusal| self.context.refuse_decoding(refusal))?;
        let visitor = WireVisitor {
            visitor,
            context: self.context,
            tags: Some(tags),
        };
        self.inner.deserialize_enum(name, variants, visitor)
    }

    fn is_human_readable(&self) -> bool {
        self.inner.is_human_readable()
    }
}

struct WireVisitor<'refusal, V> {
    visitor: V,
    context: WireContext<'refusal>,
    tags: Option<&'static EnumTags>,
}

macro_rules! forward_visit {
    ($($method:ident($value:ty)),* $(,)?) => {$(
        fn $method<E: serde::de::Error>(self, value: $value) -> Result<V::Value, E> {
            self.visitor.$method(value)
        }
    )*};
}

impl<'de, V: Visitor<'de>> Visitor<'de> for WireVisitor<'_, V> {
    type Value = V::Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.visitor.expecting(formatter)
    }

    forward_visit! {
        visit_bool(bool),
        visit_i8(i8),
        visit_i16(i16),
        visit_i32(i32),
        visit_i64(i64),
        visit_i128(i128),
        visit_u8(u8),
        visit_u16(u16),
        visit_u32(u32),
        visit_u64(u64),
        visit_u128(u128),
        visit_char(char),
        visit_str(&str),
        visit_borrowed_str(&'de str),
        visit_string(String),
        visit_bytes(&[u8]),
        visit_borrowed_bytes(&'de [u8]),
        visit_byte_buf(Vec<u8>),
    }

    fn visit_f32<E: serde::de::Error>(self, value: f32) -> Result<V::Value, E> {
        (self.context.admit(f64::from(value)))
            .map_err(|refusal| self.context.refuse_decoding(refusal))?;
        self.visitor.visit_f32(value)
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<V::Value, E> {
        (self.context.admit(value)).map_err(|refusal| self.context.refuse_decoding(refusal))?;
        self.visitor.visit_f64(value)
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<V::Value, E> {
        self.visitor.visit_none()
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<V::Value, D::Error> {
        self.visitor.visit_some(WireDeserializer {
            inner: deserializer,
            context: self.context,
        })
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<V::Value, E> {
        self.visitor.visit_unit()
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<V::Value, D::Error> {
        self.visitor.visit_newtype_struct(WireDeserializer {
            inner: deserializer,
            context: self.context,
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, elements: A) -> Result<V::Value, A::Error> {
        self.visitor.visit_seq(WireAccess {
            inner: elements,
            context: self.context,
        })
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<V::Value, A::Error> {
        let tags = (self.tags.ok_or(WireRefusal::EnumWithoutName))
            .map_err(|refusal| self.context.refuse_decoding(refusal))?;
        self.visitor.visit_enum(WireEnumAccess {
            inner: data,
            context: self.context,
            tags,
        })
    }
}

struct WireAccess<'refusal, A> {
    inner: A,
    context: WireContext<'refusal>,
}

impl<'refusal, A> WireAccess<'refusal, A> {
    fn seed<T>(&self, seed: T) -> WireSeed<'refusal, T> {
        WireSeed {
            seed,
            context: self.context,
        }
    }
}

impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for WireAccess<'_, A> {
    type Error = A::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, A::Error> {
        let seed = self.seed(seed);
        self.inner.next_element_seed(seed)
    }

    fn size_hint(&self) -> Option<usize> {
        self.inner.size_hint()
    }
}

struct WireEnumAccess<'refusal, A> {
    inner: A,
    context: WireContext<'refusal>,
    tags: &'static EnumTags,
}

impl<'de, 'refusal, A: EnumAccess<'de>> EnumAccess<'de> for WireEnumAccess<'refusal, A> {
    type Error = A::Error;
    type Variant = WireAccess<'refusal, A::Variant>;

    fn variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<(T::Value, Self::Variant), A::Error> {
        let (tag, variant) = self.inner.variant_seed(PhantomData::<u32>)?;
        let name = (self.tags.variant_of(tag))
            .map_err(|refusal| self.context.refuse_decoding::<A::Error>(refusal))?;
        let value = seed.deserialize(name.into_deserializer())?;
        Ok((
            value,
            WireAccess {
                inner: variant,
                context: self.context,
            },
        ))
    }
}

impl<'de, A: VariantAccess<'de>> VariantAccess<'de> for WireAccess<'_, A> {
    type Error = A::Error;

    fn unit_variant(self) -> Result<(), A::Error> {
        self.inner.unit_variant()
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, A::Error> {
        let seed = self.seed(seed);
        self.inner.newtype_variant_seed(seed)
    }

    fn newtype_variant<T: Deserialize<'de>>(self) -> Result<T, A::Error> {
        self.newtype_variant_seed(PhantomData)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, A::Error> {
        let visitor = WireVisitor {
            visitor,
            context: self.context,
            tags: None,
        };
        self.inner.tuple_variant(length, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, A::Error> {
        let visitor = WireVisitor {
            visitor,
            context: self.context,
            tags: None,
        };
        self.inner.struct_variant(fields, visitor)
    }
}

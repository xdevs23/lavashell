// SPDX-License-Identifier: GPL-3.0-only

use super::enum_tags::EnumTags;
use super::{WireContext, WireRefusal};
use serde::ser::{
    Impossible, Serialize, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleVariant, Serializer,
};

pub(super) struct WireValue<'value, 'refusal, T: ?Sized> {
    pub(super) value: &'value T,
    pub(super) context: WireContext<'refusal>,
}

impl<T: Serialize + ?Sized> Serialize for WireValue<'_, '_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.value.serialize(WireSerializer {
            inner: serializer,
            context: self.context,
        })
    }
}

struct WireSerializer<'refusal, S> {
    inner: S,
    context: WireContext<'refusal>,
}

impl<'refusal, S: Serializer> WireSerializer<'refusal, S> {
    fn wrap<'value, T: ?Sized>(&self, value: &'value T) -> WireValue<'value, 'refusal, T> {
        WireValue {
            value,
            context: self.context,
        }
    }

    fn tag(&self, name: &'static str, variant: &'static str) -> Result<u32, S::Error> {
        (EnumTags::of_enum(name).and_then(|tags| tags.tag_of(variant)))
            .map_err(|refusal| self.context.refuse_encoding(refusal))
    }

    fn admit(&self, number: f64) -> Result<(), S::Error> {
        self.context
            .admit(number)
            .map_err(|refusal| self.context.refuse_encoding(refusal))
    }
}

impl<'refusal, S: Serializer> Serializer for WireSerializer<'refusal, S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = WireCompound<'refusal, S::SerializeSeq>;
    type SerializeTuple = WireCompound<'refusal, S::SerializeTuple>;
    type SerializeTupleStruct = Impossible<S::Ok, S::Error>;
    type SerializeTupleVariant = WireCompound<'refusal, S::SerializeTupleVariant>;
    type SerializeMap = Impossible<S::Ok, S::Error>;
    type SerializeStruct = WireCompound<'refusal, S::SerializeStruct>;
    type SerializeStructVariant = WireCompound<'refusal, S::SerializeStructVariant>;

    fn serialize_bool(self, value: bool) -> Result<S::Ok, S::Error> {
        self.inner.serialize_bool(value)
    }

    fn serialize_i8(self, value: i8) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i8(value)
    }

    fn serialize_i16(self, value: i16) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i16(value)
    }

    fn serialize_i32(self, value: i32) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i32(value)
    }

    fn serialize_i64(self, value: i64) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i64(value)
    }

    fn serialize_i128(self, value: i128) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i128(value)
    }

    fn serialize_u8(self, value: u8) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u8(value)
    }

    fn serialize_u16(self, value: u16) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u16(value)
    }

    fn serialize_u32(self, value: u32) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u32(value)
    }

    fn serialize_u64(self, value: u64) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u64(value)
    }

    fn serialize_u128(self, value: u128) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u128(value)
    }

    fn serialize_f32(self, value: f32) -> Result<S::Ok, S::Error> {
        self.admit(f64::from(value))?;
        self.inner.serialize_f32(value)
    }

    fn serialize_f64(self, value: f64) -> Result<S::Ok, S::Error> {
        self.admit(value)?;
        self.inner.serialize_f64(value)
    }

    fn serialize_char(self, value: char) -> Result<S::Ok, S::Error> {
        self.inner.serialize_char(value)
    }

    fn serialize_str(self, value: &str) -> Result<S::Ok, S::Error> {
        self.inner.serialize_str(value)
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<S::Ok, S::Error> {
        self.inner.serialize_bytes(value)
    }

    fn serialize_none(self) -> Result<S::Ok, S::Error> {
        self.inner.serialize_none()
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<S::Ok, S::Error> {
        let value = self.wrap(value);
        self.inner.serialize_some(&value)
    }

    fn serialize_unit(self) -> Result<S::Ok, S::Error> {
        self.inner.serialize_unit()
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<S::Ok, S::Error> {
        self.inner.serialize_unit_struct(name)
    }

    fn serialize_unit_variant(
        self,
        name: &'static str,
        _declared_index: u32,
        variant: &'static str,
    ) -> Result<S::Ok, S::Error> {
        let tag = self.tag(name, variant)?;
        self.inner.serialize_unit_variant(name, tag, variant)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<S::Ok, S::Error> {
        let value = WireValue {
            value,
            context: self.context.inside_struct(name),
        };
        self.inner.serialize_newtype_struct(name, &value)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        _declared_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<S::Ok, S::Error> {
        let tag = self.tag(name, variant)?;
        let value = self.wrap(value);
        self.inner
            .serialize_newtype_variant(name, tag, variant, &value)
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<Self::SerializeSeq, S::Error> {
        let context = self.context;
        Ok(WireCompound {
            inner: self.inner.serialize_seq(length)?,
            context,
        })
    }

    fn serialize_tuple(self, length: usize) -> Result<Self::SerializeTuple, S::Error> {
        let context = self.context;
        Ok(WireCompound {
            inner: self.inner.serialize_tuple(length)?,
            context,
        })
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        _length: usize,
    ) -> Result<Self::SerializeTupleStruct, S::Error> {
        Err(self
            .context
            .refuse_encoding(WireRefusal::TupleStructWithoutWireFormat { struct_name: name }))
    }

    fn serialize_tuple_variant(
        self,
        name: &'static str,
        _declared_index: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Self::SerializeTupleVariant, S::Error> {
        let tag = self.tag(name, variant)?;
        let context = self.context;
        Ok(WireCompound {
            inner: self
                .inner
                .serialize_tuple_variant(name, tag, variant, length)?,
            context,
        })
    }

    fn serialize_map(self, _length: Option<usize>) -> Result<Self::SerializeMap, S::Error> {
        Err(self
            .context
            .refuse_encoding(WireRefusal::MapWithoutWireFormat))
    }

    fn serialize_struct(
        self,
        name: &'static str,
        length: usize,
    ) -> Result<Self::SerializeStruct, S::Error> {
        let context = self.context.inside_struct(name);
        Ok(WireCompound {
            inner: self.inner.serialize_struct(name, length)?,
            context,
        })
    }

    fn serialize_struct_variant(
        self,
        name: &'static str,
        _declared_index: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Self::SerializeStructVariant, S::Error> {
        let tag = self.tag(name, variant)?;
        let context = self.context;
        Ok(WireCompound {
            inner: self
                .inner
                .serialize_struct_variant(name, tag, variant, length)?,
            context,
        })
    }

    fn collect_seq<I>(self, elements: I) -> Result<S::Ok, S::Error>
    where
        I: IntoIterator,
        I::Item: Serialize,
    {
        let mut elements = elements.into_iter();
        let (fewest, most) = elements.size_hint();
        let mut sequence = self.serialize_seq(most.filter(|most| *most == fewest))?;
        elements.try_for_each(|element| sequence.serialize_element(&element))?;
        sequence.end()
    }

    fn is_human_readable(&self) -> bool {
        self.inner.is_human_readable()
    }
}

struct WireCompound<'refusal, C> {
    inner: C,
    context: WireContext<'refusal>,
}

impl<'refusal, C> WireCompound<'refusal, C> {
    fn wrap<'value, T: ?Sized>(&self, value: &'value T) -> WireValue<'value, 'refusal, T> {
        WireValue {
            value,
            context: self.context,
        }
    }
}

impl<C: SerializeSeq> SerializeSeq for WireCompound<'_, C> {
    type Ok = C::Ok;
    type Error = C::Error;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), C::Error> {
        let value = self.wrap(value);
        self.inner.serialize_element(&value)
    }

    fn end(self) -> Result<C::Ok, C::Error> {
        self.inner.end()
    }
}

impl<C: SerializeTuple> SerializeTuple for WireCompound<'_, C> {
    type Ok = C::Ok;
    type Error = C::Error;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), C::Error> {
        let value = self.wrap(value);
        self.inner.serialize_element(&value)
    }

    fn end(self) -> Result<C::Ok, C::Error> {
        self.inner.end()
    }
}

impl<C: SerializeTupleVariant> SerializeTupleVariant for WireCompound<'_, C> {
    type Ok = C::Ok;
    type Error = C::Error;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), C::Error> {
        let value = self.wrap(value);
        self.inner.serialize_field(&value)
    }

    fn end(self) -> Result<C::Ok, C::Error> {
        self.inner.end()
    }
}

impl<C: SerializeStruct> SerializeStruct for WireCompound<'_, C> {
    type Ok = C::Ok;
    type Error = C::Error;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), C::Error> {
        let value = self.wrap(value);
        self.inner.serialize_field(key, &value)
    }

    fn end(self) -> Result<C::Ok, C::Error> {
        self.inner.end()
    }
}

impl<C: SerializeStructVariant> SerializeStructVariant for WireCompound<'_, C> {
    type Ok = C::Ok;
    type Error = C::Error;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), C::Error> {
        let value = self.wrap(value);
        self.inner.serialize_field(key, &value)
    }

    fn end(self) -> Result<C::Ok, C::Error> {
        self.inner.end()
    }
}

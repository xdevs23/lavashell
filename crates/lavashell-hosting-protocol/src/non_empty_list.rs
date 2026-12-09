// SPDX-License-Identifier: GPL-3.0-only

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::marker::PhantomData;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonEmptyList<T, const MOST: usize> {
    items: Vec<T>,
}

impl<T, const MOST: usize> NonEmptyList<T, MOST> {
    pub fn try_new(items: Vec<T>) -> Result<Self, ListLengthOutsideBounds> {
        const { assert!(MOST > 0, "a non-empty list holds at least one item") };
        match items.len() {
            0 => Err(ListLengthOutsideBounds::Empty),
            length if length > MOST => Err(ListLengthOutsideBounds::LongerThan { most: MOST }),
            _ => Ok(Self { items }),
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.items
    }

    #[must_use]
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> NonEmptyList<U, MOST> {
        NonEmptyList {
            items: self.items.into_iter().map(f).collect(),
        }
    }

    pub fn try_map<U, E>(
        self,
        f: impl FnMut(T) -> Result<U, E>,
    ) -> Result<NonEmptyList<U, MOST>, E> {
        Ok(NonEmptyList {
            items: self
                .items
                .into_iter()
                .map(f)
                .collect::<Result<Vec<_>, _>>()?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListLengthOutsideBounds {
    #[error("the list holds no item")]
    Empty,
    #[error("the list holds more than {most} items")]
    LongerThan { most: usize },
}

impl<T: Serialize, const MOST: usize> Serialize for NonEmptyList<T, MOST> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.items.serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>, const MOST: usize> Deserialize<'de> for NonEmptyList<T, MOST> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(NonEmptyListVisitor(PhantomData))
    }
}

struct NonEmptyListVisitor<T, const MOST: usize>(PhantomData<T>);

impl<'de, T: Deserialize<'de>, const MOST: usize> Visitor<'de> for NonEmptyListVisitor<T, MOST> {
    type Value = NonEmptyList<T, MOST>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "a list of 1 to {MOST} items")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
        let mut items = Vec::new();
        while items.len() <= MOST
            && let Some(item) = sequence.next_element()?
        {
            items.push(item);
        }
        NonEmptyList::try_new(items).map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests;

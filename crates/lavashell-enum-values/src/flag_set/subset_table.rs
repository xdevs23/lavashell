// SPDX-License-Identifier: GPL-3.0-only
use super::{FlagSet, FlagStorage, bits_of};
use core::marker::PhantomData;
use core::ops::{Index, IndexMut};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsetTable<S, V> {
    values: Box<[V]>,
    sets: PhantomData<S>,
}

impl<S: FlagSet, V: Clone> SubsetTable<S, V> {
    #[must_use]
    pub fn filled(value: V) -> Self {
        Self {
            values: vec![value; S::subsets().count()].into_boxed_slice(),
            sets: PhantomData,
        }
    }

    pub fn fill(&mut self, value: V) {
        self.values.fill(value);
    }
}

impl<S: FlagStorage, V> Index<S> for SubsetTable<S, V> {
    type Output = V;

    fn index(&self, set: S) -> &V {
        &self.values[usize::from(bits_of(set))]
    }
}

impl<S: FlagStorage, V> IndexMut<S> for SubsetTable<S, V> {
    fn index_mut(&mut self, set: S) -> &mut V {
        &mut self.values[usize::from(bits_of(set))]
    }
}

#[cfg(test)]
mod tests;

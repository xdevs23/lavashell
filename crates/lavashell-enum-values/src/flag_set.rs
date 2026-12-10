// SPDX-License-Identifier: GPL-3.0-only
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;

mod subset_table;

pub use subset_table::SubsetTable;

#[macro_export]
macro_rules! flag_set {
    (
        $visibility:vis enum $flag:ident in $set:ident { $($variant:ident),+ $(,)? }
        $values_visibility:vis const ALL;
    ) => {
        $crate::enum_with_values! {
            #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
            $visibility enum $flag {
                $($variant),+
            }

            $values_visibility const ALL;
        }

        const _: () = assert!($flag::ALL.len() <= u16::BITS as usize);

        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        $visibility struct $set($crate::FlagBits<$flag>);

        impl $crate::FlagStorage for $set {
            type Flag = $flag;

            const FLAGS: &'static [$flag] = &$flag::ALL;

            fn from_flag_bits(bits: $crate::FlagBits<$flag>) -> Self {
                Self(bits)
            }

            fn flag_bits(self) -> $crate::FlagBits<$flag> {
                self.0
            }
        }

        impl ::core::fmt::Debug for $set {
            fn fmt(&self, formatter: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                formatter
                    .debug_set()
                    .entries($crate::FlagSet::iter(*self))
                    .finish()
            }
        }
    };
    (
        $visibility:vis enum $flag:ident in $set:ident { $($variant:ident => $named:ident),+ $(,)? }
        $values_visibility:vis const ALL;
    ) => {
        $crate::flag_set!(
            $visibility enum $flag in $set { $($variant),+ }
            $values_visibility const ALL;
        );

        impl $set {
            $(
                #[must_use]
                pub fn $named(self) -> bool {
                    $crate::FlagSet::contains(self, $flag::$variant)
                }
            )+
        }
    };
}

pub struct FlagBits<F> {
    bits: u16,
    flags: PhantomData<F>,
}

pub trait FlagStorage: Copy {
    type Flag: Copy + PartialEq + 'static;

    const FLAGS: &'static [Self::Flag];

    fn from_flag_bits(bits: FlagBits<Self::Flag>) -> Self;

    fn flag_bits(self) -> FlagBits<Self::Flag>;
}

pub trait FlagSet: FlagStorage {
    #[must_use]
    fn new(flags: impl IntoIterator<Item = Self::Flag>) -> Self {
        set_of((flags.into_iter()).fold(0, |bits, flag| bits | bit_of::<Self>(flag)))
    }

    #[must_use]
    fn all() -> Self {
        Self::new(Self::FLAGS.iter().copied())
    }

    #[must_use]
    fn contains(self, flag: Self::Flag) -> bool {
        bits_of(self) & bit_of::<Self>(flag) != 0
    }

    #[must_use]
    fn with(self, flag: Self::Flag) -> Self {
        set_of(bits_of(self) | bit_of::<Self>(flag))
    }

    #[must_use]
    fn without(self, flag: Self::Flag) -> Self {
        set_of(bits_of(self) & !bit_of::<Self>(flag))
    }

    #[must_use]
    fn union(self, other: Self) -> Self {
        set_of(bits_of(self) | bits_of(other))
    }

    #[must_use]
    fn intersection(self, other: Self) -> Self {
        set_of(bits_of(self) & bits_of(other))
    }

    #[must_use]
    fn is_empty(self) -> bool {
        bits_of(self) == 0
    }

    #[must_use]
    fn is_subset_of(self, other: Self) -> bool {
        bits_of(self) & !bits_of(other) == 0
    }

    fn subsets() -> impl Iterator<Item = Self> {
        (0..=bits_of(Self::all())).map(set_of)
    }

    fn iter(self) -> impl Iterator<Item = Self::Flag> {
        (Self::FLAGS.iter().copied()).filter(move |&flag| self.contains(flag))
    }
}

impl<S: FlagStorage> FlagSet for S {}

fn set_of<S: FlagStorage>(bits: u16) -> S {
    S::from_flag_bits(FlagBits {
        bits,
        flags: PhantomData,
    })
}

fn bits_of<S: FlagStorage>(set: S) -> u16 {
    set.flag_bits().bits
}

fn bit_of<S: FlagStorage>(flag: S::Flag) -> u16 {
    (S::FLAGS.iter())
        .position(|&listed| listed == flag)
        .map_or(0, |at| 1 << at)
}

impl<F> Clone for FlagBits<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for FlagBits<F> {}

impl<F> Default for FlagBits<F> {
    fn default() -> Self {
        Self {
            bits: 0,
            flags: PhantomData,
        }
    }
}

impl<F> PartialEq for FlagBits<F> {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl<F> Eq for FlagBits<F> {}

impl<F> Hash for FlagBits<F> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::FlagSet;
use std::ops::BitOr;

pub(crate) fn flag_bits<S: FlagSet>(set: S, bit: impl Fn(S::Flag) -> u32) -> u32 {
    set.iter().map(bit).fold(0, BitOr::bitor)
}

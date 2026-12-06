// SPDX-License-Identifier: GPL-3.0-only

use super::NumberDomain;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum WireRefusal {
    #[error("the enum {enum_name} has no wire tags")]
    EnumWithoutTags { enum_name: &'static str },
    #[error("an enum arrived without its name")]
    EnumWithoutName,
    #[error("the variant {variant} of the enum {enum_name} has no wire tag")]
    VariantWithoutTag {
        enum_name: &'static str,
        variant: &'static str,
    },
    #[error("the wire tag {tag} names no variant of the enum {enum_name}")]
    UnknownTag { enum_name: &'static str, tag: u32 },
    #[error("the tuple struct {struct_name} has no wire format")]
    TupleStructWithoutWireFormat { struct_name: &'static str },
    #[error("a map has no wire format")]
    MapWithoutWireFormat,
    #[error("the number {number} lies outside the {domain:?} numbers")]
    NumberOutside {
        number: RefusedNumber,
        domain: NumberDomain,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct RefusedNumber(pub f64);

impl PartialEq for RefusedNumber {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl fmt::Display for RefusedNumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

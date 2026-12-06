// SPDX-License-Identifier: GPL-3.0-only

use super::WireRefusal;
use super::registry::WIRE_ENUMS;
use std::cmp::Ordering;

pub(crate) struct EnumTags {
    pub(crate) name: &'static str,
    pub(crate) variants: &'static [VariantTag],
}

pub(crate) struct VariantTag {
    pub(crate) tag: u32,
    pub(crate) variant: &'static str,
}

impl EnumTags {
    pub(super) fn of_enum(enum_name: &'static str) -> Result<&'static Self, WireRefusal> {
        (WIRE_ENUMS.binary_search_by(|tags| tags.name.as_bytes().cmp(enum_name.as_bytes())))
            .ok()
            .and_then(|index| WIRE_ENUMS.get(index))
            .ok_or(WireRefusal::EnumWithoutTags { enum_name })
    }

    pub(super) fn tag_of(&self, variant: &'static str) -> Result<u32, WireRefusal> {
        (self.variants.iter())
            .find(|listed| listed.variant == variant)
            .map(|listed| listed.tag)
            .ok_or(WireRefusal::VariantWithoutTag {
                enum_name: self.name,
                variant,
            })
    }

    pub(super) fn variant_of(&self, tag: u32) -> Result<&'static str, WireRefusal> {
        (self.variants.iter())
            .find(|listed| listed.tag == tag)
            .map(|listed| listed.variant)
            .ok_or(WireRefusal::UnknownTag {
                enum_name: self.name,
                tag,
            })
    }
}

pub(super) const fn tags_are_unique(tags: &[u32]) -> bool {
    let mut first = 0;
    while first < tags.len() {
        let mut second = first + 1;
        while second < tags.len() {
            if tags[first] == tags[second] {
                return false;
            }
            second += 1;
        }
        first += 1;
    }
    true
}

pub(super) const fn names_are_unique(names: &[&str]) -> bool {
    let mut first = 0;
    while first < names.len() {
        let mut second = first + 1;
        while second < names.len() {
            if matches!(compare_names(names[first], names[second]), Ordering::Equal) {
                return false;
            }
            second += 1;
        }
        first += 1;
    }
    true
}

pub(super) const fn names_ascend(names: &[&str]) -> bool {
    let mut index = 1;
    while index < names.len() {
        if !matches!(
            compare_names(names[index - 1], names[index]),
            Ordering::Less
        ) {
            return false;
        }
        index += 1;
    }
    true
}

const fn compare_names(first: &str, second: &str) -> Ordering {
    let (first, second) = (first.as_bytes(), second.as_bytes());
    let mut index = 0;
    while index < first.len() && index < second.len() {
        if first[index] != second[index] {
            return if first[index] < second[index] {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        index += 1;
    }
    if first.len() == second.len() {
        Ordering::Equal
    } else if first.len() < second.len() {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

macro_rules! wire_enums {
    (
        $(
            $name:literal for $listed:ty {
                $($tag:literal => $variant:ident),+ $(,)?
            }
        )*
    ) => {
        $(
            const _: () = assert!(
                $crate::wire_format::enum_tags::tags_are_unique(&[$($tag),+]),
                concat!("two variants of ", $name, " share a wire tag"),
            );
            const _: () = assert!(
                $crate::wire_format::enum_tags::names_are_unique(&[$(stringify!($variant)),+]),
                concat!("a variant of ", $name, " is listed twice"),
            );
            const _: fn(&$listed) -> u32 = {
                type Listed = $listed;
                |value| match value {
                    $(Listed::$variant { .. } => $tag,)+
                }
            };
        )*

        pub(crate) const WIRE_ENUMS: &[$crate::wire_format::enum_tags::EnumTags] = &[$(
            $crate::wire_format::enum_tags::EnumTags {
                name: $name,
                variants: &[$($crate::wire_format::enum_tags::VariantTag {
                    tag: $tag,
                    variant: stringify!($variant),
                }),+],
            },
        )*];

        const _: () = assert!(
            $crate::wire_format::enum_tags::names_ascend(&[$($name),*]),
            "the enums are not listed in ascending order of their names",
        );
    };
}

pub(super) use wire_enums;

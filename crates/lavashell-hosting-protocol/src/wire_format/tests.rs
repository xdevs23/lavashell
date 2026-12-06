// SPDX-License-Identifier: GPL-3.0-only

mod enum_trace;

use super::registry::WIRE_ENUMS;
use super::{WireDecodeError, WireEncodeError, WireRefusal, decode, encode};
use crate::hello::HostHello;
use crate::messages::GuestHead;
use crate::{AccessibilityChange, GuestHello, GuestList, HostMessage, SceneElement};
use enum_trace::StreamTrace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type VariantsByEnum = BTreeMap<&'static str, BTreeSet<&'static str>>;

const ONLY_INSIDE_KEYFRAMES: [&str; 2] = ["Direction", "Repeat"];

fn trace_every_frame() -> StreamTrace {
    let mut trace = StreamTrace::default();
    trace.trace_from::<GuestHello>();
    trace.trace_from::<HostHello>();
    trace.trace_from::<GuestHead>();
    trace.trace_from::<SceneElement>();
    trace.trace_from::<AccessibilityChange>();
    trace.trace_from::<HostMessage>();
    trace
}

fn reached_from_every_frame() -> VariantsByEnum {
    (trace_every_frame().into_variants().into_iter())
        .map(|(name, variants)| (name, variants.iter().copied().collect()))
        .collect()
}

fn tagged() -> VariantsByEnum {
    (WIRE_ENUMS.iter())
        .map(|tags| {
            let variants = tags.variants.iter().map(|tag| tag.variant).collect();
            (tags.name, variants)
        })
        .collect()
}

#[test]
fn every_enum_reachable_on_the_stream_has_wire_tags_for_exactly_its_variants() {
    let tagged = tagged();
    for (name, variants) in reached_from_every_frame() {
        assert_eq!(tagged.get(name), Some(&variants), "the wire tags of {name}");
    }
}

#[test]
fn a_trace_cannot_build_keyframes_so_only_the_enums_inside_them_stay_unreached() {
    let reached = reached_from_every_frame();
    let unreached: BTreeSet<_> = (tagged().into_keys())
        .filter(|name| !reached.contains_key(name))
        .collect();
    assert_eq!(unreached, BTreeSet::from(ONLY_INSIDE_KEYFRAMES));
}

#[derive(Serialize)]
enum Untagged {
    Only,
}

#[test]
fn an_enum_without_wire_tags_fails_to_encode() {
    assert!(matches!(
        encode(&Untagged::Only, Vec::new()),
        Err(WireEncodeError::Refused(WireRefusal::EnumWithoutTags {
            enum_name: "Untagged"
        }))
    ));
}

#[test]
fn a_wire_tag_that_names_no_variant_fails_to_decode() {
    assert!(matches!(
        decode::<GuestList>(&[2]),
        Err(WireDecodeError::Refused(WireRefusal::UnknownTag {
            enum_name: "GuestList",
            tag: 2
        }))
    ));
}

#[test]
fn no_value_on_the_stream_takes_a_shape_without_a_wire_format() {
    assert_eq!(trace_every_frame().refused(), []);
}

#[derive(Debug, Serialize, Deserialize)]
struct Pair(u8, u8);

#[test]
fn a_tuple_struct_fails_to_encode_and_to_decode() {
    let refusal = WireRefusal::TupleStructWithoutWireFormat {
        struct_name: "Pair",
    };
    assert!(matches!(
        encode(&Pair(1, 2), Vec::new()),
        Err(WireEncodeError::Refused(refused)) if refused == refusal
    ));
    assert!(matches!(
        decode::<Pair>(&[1, 2]),
        Err(WireDecodeError::Refused(refused)) if refused == refusal
    ));
}

#[test]
fn a_map_fails_to_encode_and_to_decode() {
    assert!(matches!(
        encode(&BTreeMap::from([(1_u8, 2_u8)]), Vec::new()),
        Err(WireEncodeError::Refused(WireRefusal::MapWithoutWireFormat))
    ));
    assert!(matches!(
        decode::<BTreeMap<u8, u8>>(&[1, 1, 2]),
        Err(WireDecodeError::Refused(WireRefusal::MapWithoutWireFormat))
    ));
}

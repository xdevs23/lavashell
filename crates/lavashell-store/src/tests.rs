// SPDX-License-Identifier: GPL-3.0-only

use crate::contender::RankedContenders;
use crate::{
    ContenderLayer, ContenderRank, ProbeFailure, ProbeOutcome, Selected, SelectionError, Store,
    SurfaceKey,
};

#[derive(Default)]
struct Names(Vec<&'static str>);

#[derive(Default)]
struct Counter(u32);

#[test]
fn a_layer_registered_twice_keeps_both_additions() {
    let mut store = Store::default();
    store.layer(|names: &mut Names| names.0.push("first"));
    store.layer(|names: &mut Names| names.0.push("second"));

    let read_once = store.get::<Names>().map(|names| names.0.as_slice());
    let read_again = store.get::<Names>().map(|names| names.0.as_slice());
    assert_eq!(read_once, Some(["first", "second"].as_slice()));
    assert_eq!(read_again, read_once);
}

#[test]
fn a_layer_nobody_registered_is_absent() {
    assert!(Store::default().get::<Names>().is_none());
}

#[test]
fn two_layers_do_not_see_each_other() {
    let mut store = Store::default();
    store.layer(|names: &mut Names| names.0.push("only"));
    store.layer(|counter: &mut Counter| counter.0 += 1);

    assert_eq!(
        store.get::<Names>().map(|names| names.0.as_slice()),
        Some(["only"].as_slice())
    );
    assert_eq!(store.get::<Counter>().map(|counter| counter.0), Some(1));
}

type ScriptedOutcome = ProbeOutcome<u32, &'static str>;

fn contenders_scripted(
    scripts: &[(&'static str, ContenderRank, ScriptedOutcome)],
) -> RankedContenders<ScriptedOutcome> {
    let mut contenders = RankedContenders::default();
    for &(name, rank, outcome) in scripts {
        contenders.push(name, rank, outcome);
    }
    contenders
}

fn names_in_probe_order(registered: &[(&'static str, ContenderRank)]) -> Vec<&'static str> {
    let mut contenders = RankedContenders::default();
    for &(name, rank) in registered {
        contenders.push(name, rank, name);
    }
    let mut probed = Vec::new();
    let outcome = contenders.select::<(), ()>(|&name| {
        probed.push(name);
        ProbeOutcome::Unavailable
    });
    assert_eq!(
        outcome,
        Err(SelectionError::NoneAvailable { failures: vec![] })
    );
    probed
}

#[test]
fn select_probes_contenders_by_rank_then_name_whatever_the_registration_order() {
    let registered = [
        ("reference", ContenderRank::Fallback),
        ("second", ContenderRank::Preferred),
        ("first", ContenderRank::Preferred),
        ("plain", ContenderRank::Standard),
    ];
    let mut reversed = registered;
    reversed.reverse();

    let expected = ["first", "second", "plain", "reference"];
    assert_eq!(names_in_probe_order(&registered), expected);
    assert_eq!(names_in_probe_order(&reversed), expected);
}

#[test]
fn select_returns_the_first_ready_contender_in_rank_order_with_the_failures_passed_over() {
    let contenders = contenders_scripted(&[
        ("reference", ContenderRank::Fallback, ProbeOutcome::Ready(1)),
        (
            "lost",
            ContenderRank::Preferred,
            ProbeOutcome::Failed("device lost"),
        ),
        (
            "absent",
            ContenderRank::Preferred,
            ProbeOutcome::Unavailable,
        ),
        ("plain", ContenderRank::Standard, ProbeOutcome::Ready(4)),
    ]);
    let mut probed = Vec::new();

    let selected = contenders.select(|&outcome| {
        probed.push(outcome);
        outcome
    });

    assert_eq!(
        selected,
        Ok(Selected {
            name: "plain",
            value: 4,
            passed_over: vec![ProbeFailure {
                name: "lost",
                error: "device lost",
            }],
        })
    );
    assert_eq!(
        probed,
        [
            ProbeOutcome::Unavailable,
            ProbeOutcome::Failed("device lost"),
            ProbeOutcome::Ready(4),
        ]
    );
}

#[test]
fn select_reports_every_failure_in_rank_order_and_no_unavailable_contender() {
    let contenders = contenders_scripted(&[
        (
            "lost",
            ContenderRank::Fallback,
            ProbeOutcome::Failed("device lost"),
        ),
        (
            "absent",
            ContenderRank::Preferred,
            ProbeOutcome::Unavailable,
        ),
        (
            "denied",
            ContenderRank::Standard,
            ProbeOutcome::Failed("permission denied"),
        ),
    ]);

    let outcome = contenders.select(|&outcome| outcome);

    assert_eq!(
        outcome,
        Err(SelectionError::NoneAvailable {
            failures: vec![
                ProbeFailure {
                    name: "denied",
                    error: "permission denied",
                },
                ProbeFailure {
                    name: "lost",
                    error: "device lost",
                },
            ],
        })
    );
}

#[test]
fn select_fails_for_a_name_registered_twice_before_probing() {
    let contenders = contenders_scripted(&[
        ("twice", ContenderRank::Preferred, ProbeOutcome::Ready(1)),
        ("other", ContenderRank::Standard, ProbeOutcome::Ready(2)),
        ("twice", ContenderRank::Fallback, ProbeOutcome::Ready(3)),
    ]);
    let mut probed = Vec::new();

    let outcome = contenders.select(|&outcome| {
        probed.push(outcome);
        outcome
    });

    assert_eq!(
        outcome,
        Err(SelectionError::NameRegisteredTwice { name: "twice" })
    );
    assert_eq!(probed, Vec::<ScriptedOutcome>::new());
}

#[test]
fn a_contender_layer_selects_from_what_was_registered_in_the_store() {
    let mut store = Store::default();
    ContenderLayer::register(&mut store, "plain", ContenderRank::Standard, 4_u32);
    ContenderLayer::register(&mut store, "preferred", ContenderRank::Preferred, 7_u32);

    let selected =
        ContenderLayer::select_from(&store, |&value: &u32| ProbeOutcome::<u32, ()>::Ready(value));

    assert_eq!(
        selected,
        Ok(Selected {
            name: "preferred",
            value: 7,
            passed_over: vec![],
        })
    );
}

#[test]
fn a_contender_layer_nobody_registered_selects_nothing() {
    let outcome = ContenderLayer::<u32>::select_from(&Store::default(), |&value| {
        ProbeOutcome::<u32, ()>::Ready(value)
    });

    assert_eq!(
        outcome,
        Err(SelectionError::NoneAvailable { failures: vec![] })
    );
}

#[test]
fn every_surface_key_differs_from_the_keys_issued_before_it() {
    let issued = [
        SurfaceKey::unique(),
        SurfaceKey::unique(),
        SurfaceKey::unique(),
    ];
    assert_ne!(issued[0], issued[1]);
    assert_ne!(issued[1], issued[2]);
    assert_ne!(issued[0], issued[2]);
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::FlagSet;

crate::flag_set!(pub(crate) enum Light in Lights { Red, Green, Blue } const ALL;);

#[test]
fn the_set_of_all_flags_lists_each_in_declaration_order_and_the_default_set_is_empty() {
    let all: Vec<u8> = Lights::all().iter().map(|light| light as u8).collect();
    assert_eq!(all, [0, 1, 2]);
    assert!(Lights::default().is_empty());
}

#[test]
fn adding_or_removing_a_flag_leaves_the_other_flags_as_they_were() {
    let green = Lights::new([Light::Green]);
    let green_and_blue = green.with(Light::Blue);
    assert_eq!(green_and_blue, Lights::new([Light::Green, Light::Blue]));
    assert_eq!(
        green_and_blue.without(Light::Green),
        Lights::new([Light::Blue])
    );
    assert_eq!(green.with(Light::Green), green);
    assert_eq!(green.without(Light::Red), green);
}

#[test]
fn a_union_holds_the_flags_of_either_set_and_an_intersection_those_of_both() {
    let red_and_green = Lights::new([Light::Red, Light::Green]);
    let green_and_blue = Lights::new([Light::Green, Light::Blue]);
    assert_eq!(red_and_green.union(green_and_blue), Lights::all());
    assert_eq!(
        red_and_green.intersection(green_and_blue),
        Lights::new([Light::Green])
    );
}

#[test]
fn every_set_built_by_the_set_operations_holds_only_the_flags_it_lists() {
    let red_and_blue = Lights::new([Light::Red, Light::Blue]);
    let green = Lights::new([Light::Green]);
    let built = [
        Lights::default(),
        Lights::all(),
        red_and_blue,
        red_and_blue.with(Light::Green),
        red_and_blue.without(Light::Red),
        Lights::default().without(Light::Blue),
        red_and_blue.union(green),
        red_and_blue.intersection(green),
        Lights::all().intersection(red_and_blue),
    ];
    for set in built.into_iter().chain(Lights::subsets()) {
        assert_eq!(Lights::new(set.iter()), set, "{set:?}");
        assert_eq!(set.union(Lights::all()), Lights::all(), "{set:?}");
    }
}

#[test]
fn a_set_lies_in_every_set_holding_each_of_its_flags_and_in_no_other() {
    let green = Lights::new([Light::Green]);
    assert!(Lights::default().is_subset_of(green));
    assert!(green.is_subset_of(green));
    assert!(green.is_subset_of(Lights::all()));
    assert!(!green.is_subset_of(Lights::new([Light::Red, Light::Blue])));
    assert!(!Lights::all().is_subset_of(green));
}

#[test]
fn the_subsets_list_every_combination_of_flags_once() {
    let subsets: Vec<Lights> = Lights::subsets().collect();
    assert_eq!(subsets.len(), 1 << Light::ALL.len());
    for subset in &subsets {
        assert_eq!(subsets.iter().filter(|other| *other == subset).count(), 1);
        assert!(subset.is_subset_of(Lights::all()));
    }
    assert!(subsets.contains(&Lights::default()));
    assert!(subsets.contains(&Lights::all()));
}

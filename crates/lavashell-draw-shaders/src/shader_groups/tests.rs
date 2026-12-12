// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use ShaderFeature::{
    AxisRounded, Clips, Crossings, Edges, Fields, Gradient, PartialCoverage, Paths, Shadow,
};
use lavashell_enum_values::FlagSet;

fn holds_every_implied_feature(features: ShaderFeatures) -> bool {
    let implies = |held: ShaderFeature, implied: ShaderFeature| {
        !features.contains(held) || features.contains(implied)
    };
    implies(Paths, Crossings)
        && implies(Crossings, Edges)
        && implies(Clips, Edges)
        && implies(Fields, Edges)
        && implies(Edges, AxisRounded)
        && implies(AxisRounded, PartialCoverage)
        && implies(Shadow, PartialCoverage)
        && implies(Gradient, PartialCoverage)
}

#[test]
fn every_group_is_a_feature_set_holding_what_its_features_imply_and_each_such_set_is_a_group() {
    let groups: Vec<ShaderFeatures> = ShaderGroup::every().map(ShaderGroup::features).collect();
    let closed: Vec<ShaderFeatures> = ShaderFeatures::subsets()
        .filter(|&features| holds_every_implied_feature(features))
        .collect();
    assert_eq!(groups, closed);
}

#[test]
fn empty_full_cover_plus_four_free_combinations_of_shadow_and_gradient_times_fourteen_shape_sets_give_fifty_seven_groups()
 {
    assert_eq!(ShaderGroup::every().count(), 1 + 4 * 14);
}

#[test]
fn closing_a_feature_set_adds_exactly_the_features_it_implies() {
    assert_eq!(
        ShaderFeatures::new([Paths]).closed(),
        ShaderFeatures::new([Paths, Crossings, Edges, AxisRounded, PartialCoverage])
    );
    assert_eq!(
        ShaderFeatures::new([Clips, Gradient]).closed(),
        ShaderFeatures::new([Clips, Edges, AxisRounded, Gradient, PartialCoverage])
    );
    assert_eq!(
        ShaderFeatures::new([Shadow]).closed(),
        ShaderFeatures::new([Shadow, PartialCoverage])
    );
    assert_eq!(
        ShaderFeatures::new([AxisRounded]).closed(),
        ShaderFeatures::new([AxisRounded, PartialCoverage])
    );
    assert_eq!(
        ShaderFeatures::new([PartialCoverage]).closed(),
        ShaderFeatures::new([PartialCoverage])
    );
    assert_eq!(
        ShaderFeatures::new([Fields]).closed(),
        ShaderFeatures::new([Fields, Edges, AxisRounded, PartialCoverage])
    );
}

#[test]
fn the_class_of_needs_is_the_menu_group_inside_every_other_menu_group_serving_them() {
    for needs in ShaderGroup::every().map(ShaderGroup::features) {
        let class = MenuGroup::class_of(needs).group();
        assert!(class.serves(needs), "{needs:?}");
        for menu in MenuGroup::ALL
            .into_iter()
            .filter(|menu| menu.group().serves(needs))
        {
            assert!(
                class.features().is_subset_of(menu.group().features()),
                "{needs:?} {menu:?}"
            );
        }
    }
}

#[test]
fn every_partition_holds_the_full_group_and_routes_needs_only_to_a_member_serving_them() {
    let flat = |_menu: MenuGroup, _needs: ShaderFeatures| Some(1);
    for members in MenuGroups::partitions() {
        let partition = Partition::of(members, flat);
        assert!(partition.members().contains(MenuGroup::Full));
        for needs in ShaderFeatures::subsets() {
            let menu = partition.menu_of(needs);
            assert!(members.contains(menu), "{members:?} {needs:?}");
            assert!(menu.group().serves(needs.closed()), "{members:?} {needs:?}");
        }
    }
}

#[test]
fn needs_go_to_the_cheapest_serving_member_and_to_the_smaller_one_when_costs_are_equal() {
    let members = MenuGroups::new([MenuGroup::Curves, MenuGroup::Clipped]);
    let curves_costly = |menu: MenuGroup, _needs: ShaderFeatures| {
        Some(if menu == MenuGroup::Curves { 9 } else { 4 })
    };
    let edges = ShaderFeatures::new([Edges]);
    assert_eq!(
        Partition::of(members, curves_costly).menu_of(edges),
        MenuGroup::Clipped
    );
    let flat = |_menu: MenuGroup, _needs: ShaderFeatures| Some(4);
    assert_eq!(
        Partition::of(members, flat).menu_of(edges),
        MenuGroup::Curves
    );
    let unmeasured = |_menu: MenuGroup, _needs: ShaderFeatures| None;
    assert_eq!(
        Partition::of(members, unmeasured).menu_of(edges),
        MenuGroup::Full
    );
}

#[test]
fn the_specialized_partition_enables_every_menu_group_and_routes_each_need_to_its_class() {
    let specialized = Partition::specialized();
    assert_eq!(specialized.members(), MenuGroups::all());
    for needs in ShaderFeatures::subsets() {
        assert_eq!(
            specialized.menu_of(needs),
            MenuGroup::class_of(needs),
            "{needs:?}"
        );
    }
    assert_eq!(
        specialized.menu_of(ShaderFeatures::default()),
        MenuGroup::Rects
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([PartialCoverage])),
        MenuGroup::PartialRects
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([AxisRounded])),
        MenuGroup::AxisRounded
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([AxisRounded, Gradient])),
        MenuGroup::Gradients
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Shadow])),
        MenuGroup::PureShadows
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Gradient])),
        MenuGroup::RectGradients
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Edges, Crossings, Paths])),
        MenuGroup::Paths
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Edges, Clips, Crossings, Paths])),
        MenuGroup::Paths
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Edges, Clips, Crossings, Gradient])),
        MenuGroup::ClippedGradients
    );
    assert_eq!(
        specialized.menu_of(ShaderFeatures::new([Edges, Crossings, Paths, Gradient])),
        MenuGroup::Full
    );
}

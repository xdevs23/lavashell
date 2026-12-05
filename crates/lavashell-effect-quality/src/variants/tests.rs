// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn offered(variant: char, quality: u32) -> OfferedVariant<char> {
    OfferedVariant {
        variant,
        quality: VariantQuality(quality),
    }
}

#[test]
fn the_variant_of_the_highest_quality_is_preferred_wherever_it_is_offered() {
    assert_eq!(
        OfferedVariant::most_preferred([offered('a', 1), offered('b', 3), offered('c', 2)]),
        Some('b')
    );
}

#[test]
fn of_variants_of_equal_quality_the_first_offered_is_preferred() {
    assert_eq!(
        OfferedVariant::most_preferred([offered('a', 1), offered('b', 2), offered('c', 2)]),
        Some('b')
    );
}

#[test]
fn nothing_is_preferred_when_nothing_is_offered() {
    assert_eq!(OfferedVariant::<char>::most_preferred([]), None);
}

// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Color;
use crate::units::SpExt;

fn style_in(layout_direction: LayoutDirection) -> TextStyle {
    TextStyle {
        layout_direction,
        ..TextStyle::new("sans-serif", 14.sp(), Color::WHITE)
    }
}

#[test]
fn the_first_strong_character_sets_the_paragraph_direction_in_either_layout() {
    let right_to_left = style_in(LayoutDirection::RightToLeft);
    let left_to_right = style_in(LayoutDirection::LeftToRight);
    assert_eq!(
        right_to_left.paragraph_direction("(1) Hello!"),
        LayoutDirection::LeftToRight
    );
    assert_eq!(
        left_to_right.paragraph_direction("(1) שלום Hello"),
        LayoutDirection::RightToLeft
    );
    assert_eq!(
        left_to_right.paragraph_direction("مرحبا"),
        LayoutDirection::RightToLeft
    );
}

#[test]
fn a_paragraph_without_a_strong_character_takes_the_layout_direction() {
    for direction in LayoutDirection::ALL {
        assert_eq!(
            style_in(direction).paragraph_direction("12:30 !"),
            direction
        );
        assert_eq!(style_in(direction).paragraph_direction(""), direction);
    }
}

#[test]
fn strong_characters_inside_an_isolate_do_not_set_the_paragraph_direction() {
    let style = style_in(LayoutDirection::LeftToRight);
    assert_eq!(
        style.paragraph_direction("\u{2066}Hello\u{2069} שלום"),
        LayoutDirection::RightToLeft
    );
    assert_eq!(
        style.paragraph_direction("\u{2068}שלום"),
        LayoutDirection::LeftToRight
    );
}

// SPDX-License-Identifier: GPL-3.0-only
use crate::system_colors::{SystemColorsReading, color_of_argb};
use lavashell_core::geometry::Color;
use std::convert::Infallible;

pub(super) fn system_colors() -> SystemColorsReading {
    let palette = |[red, green, blue]: [u8; 3]| [i32::from_be_bytes([0xff, red, green, blue]); 13];
    SystemColorsReading {
        neutral1: palette([0x67, 0x89, 0xab]),
        neutral2: palette([0x78, 0x9a, 0xbc]),
        accent1: palette([0x34, 0x56, 0x78]),
        accent2: palette([0x45, 0x67, 0x89]),
        accent3: palette([0x56, 0x78, 0x9a]),
    }
}

#[test]
fn a_color_int_of_aosp_keeps_its_alpha_and_channels() {
    let argb = i32::from_be_bytes([0x80, 0x12, 0x34, 0x56]);
    assert_eq!(color_of_argb(argb), Color::rgba(0x0012_3456, 0x80));
    assert_eq!(color_of_argb(-1), Color::rgb(0x00ff_ffff));
}

#[test]
fn the_reading_asks_for_each_color_by_the_resource_id_that_aosp_publishes_for_it() {
    let Ok(resources) = SystemColorsReading::read(Ok::<_, Infallible>);
    let published_neutral2_1000 = 0x0106_0036;
    let published_accent1_0 = 0x0106_0037;
    let published_accent3_1000 = 0x0106_005d;
    assert_eq!(resources.neutral2[12], published_neutral2_1000);
    assert_eq!(resources.accent1[0], published_accent1_0);
    assert_eq!(resources.accent3[12], published_accent3_1000);
}

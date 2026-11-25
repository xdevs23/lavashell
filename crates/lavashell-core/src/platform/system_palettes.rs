// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemPalette {
    pub shade_0: Color,
    pub shade_10: Color,
    pub shade_50: Color,
    pub shade_100: Color,
    pub shade_200: Color,
    pub shade_300: Color,
    pub shade_400: Color,
    pub shade_500: Color,
    pub shade_600: Color,
    pub shade_700: Color,
    pub shade_800: Color,
    pub shade_900: Color,
    pub shade_1000: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemPalettes {
    pub primary: SystemPalette,
    pub secondary: SystemPalette,
    pub tertiary: SystemPalette,
    pub neutral: SystemPalette,
    pub neutral_variant: SystemPalette,
}

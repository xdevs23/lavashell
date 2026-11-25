// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::Color;
use lavashell_core::platform::{SystemPalette, SystemPalettes};

const SHADES_PER_PALETTE: usize = 13;
// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/d421944917ea9ddc424527c9a218b4cc94b2cec1
const SYSTEM_NEUTRAL1_0: i32 = 0x0106_001d;

type PaletteReading = [i32; SHADES_PER_PALETTE];

pub(crate) struct SystemColorsReading {
    pub(crate) neutral1: PaletteReading,
    pub(crate) neutral2: PaletteReading,
    pub(crate) accent1: PaletteReading,
    pub(crate) accent2: PaletteReading,
    pub(crate) accent3: PaletteReading,
}

impl SystemColorsReading {
    pub(crate) fn read<E>(
        mut color_of_resource: impl FnMut(i32) -> Result<i32, E>,
    ) -> Result<Self, E> {
        let mut resources = SYSTEM_NEUTRAL1_0..;
        let mut read_palette = || {
            let mut palette = [0; SHADES_PER_PALETTE];
            for (argb, resource) in palette.iter_mut().zip(&mut resources) {
                *argb = color_of_resource(resource)?;
            }
            Ok(palette)
        };
        Ok(Self {
            neutral1: read_palette()?,
            neutral2: read_palette()?,
            accent1: read_palette()?,
            accent2: read_palette()?,
            accent3: read_palette()?,
        })
    }
}

impl From<SystemColorsReading> for SystemPalettes {
    fn from(reading: SystemColorsReading) -> Self {
        Self {
            primary: palette_of(reading.accent1),
            secondary: palette_of(reading.accent2),
            tertiary: palette_of(reading.accent3),
            neutral: palette_of(reading.neutral1),
            neutral_variant: palette_of(reading.neutral2),
        }
    }
}

fn palette_of(reading: PaletteReading) -> SystemPalette {
    let colors = reading.map(color_of_argb);
    SystemPalette {
        shade_0: colors[0],
        shade_10: colors[1],
        shade_50: colors[2],
        shade_100: colors[3],
        shade_200: colors[4],
        shade_300: colors[5],
        shade_400: colors[6],
        shade_500: colors[7],
        shade_600: colors[8],
        shade_700: colors[9],
        shade_800: colors[10],
        shade_900: colors[11],
        shade_1000: colors[12],
    }
}

pub(crate) fn color_of_argb(argb: i32) -> Color {
    let [alpha, red, green, blue] = argb.to_be_bytes();
    Color::rgba(u32::from_be_bytes([0, red, green, blue]), alpha)
}

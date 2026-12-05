// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::langid;
use lavashell_core::geometry::Color;
use lavashell_core::platform::{KeyRepeat, PlatformFacts, SystemPalette, SystemPalettes};
use lavashell_core::units::DpExt;
use std::sync::Arc;
use std::time::Duration;

pub const LONG_PRESS: Duration = Duration::from_millis(300);
pub const DOUBLE_PRESS: Duration = Duration::from_millis(300);
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub const REPEAT_INTERVAL: Duration = Duration::from_millis(50);

#[must_use]
pub fn facts() -> PlatformFacts {
    PlatformFacts {
        slop: Some(8.dp()),
        caret_width: Some(1.dp()),
        long_press: LONG_PRESS,
        double_press: DOUBLE_PRESS,
        key_repeat: KeyRepeat::new(REPEAT_DELAY, REPEAT_INTERVAL),
        locales: vec![langid!("en")],
        ..PlatformFacts::default()
    }
}

#[must_use]
pub fn system_palettes() -> Arc<SystemPalettes> {
    Arc::new(SystemPalettes {
        primary: palette_of(Color::rgb(0x0034_5678)),
        secondary: palette_of(Color::rgb(0x0045_6789)),
        tertiary: palette_of(Color::rgb(0x0056_789a)),
        neutral: palette_of(Color::rgb(0x0067_89ab)),
        neutral_variant: palette_of(Color::rgb(0x0078_9abc)),
    })
}

fn palette_of(color: Color) -> SystemPalette {
    SystemPalette {
        shade_0: color,
        shade_10: color,
        shade_50: color,
        shade_100: color,
        shade_200: color,
        shade_300: color,
        shade_400: color,
        shade_500: color,
        shade_600: color,
        shade_700: color,
        shade_800: color,
        shade_900: color,
        shade_1000: color,
    }
}

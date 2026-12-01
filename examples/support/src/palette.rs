// SPDX-License-Identifier: GPL-3.0-only
use crate::{BODY, Theme};
use lavashell::core::platform::COLOR_SCHEME;
use lavashell::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TealPalette {
    pub background: Color,
    pub sidebar: Color,
    pub card: Color,
    pub active: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub on_accent: Color,
}

impl TealPalette {
    pub const DARK: Self = Self {
        background: Color::rgb(0x0010_2833),
        sidebar: Color::rgb(0x000b_1d28),
        card: Color::rgb(0x0017_3640),
        active: Color::rgb(0x0021_454e),
        line: Color::rgb(0x0028_4650),
        text: Color::rgb(0x00f0_f4ed),
        muted: Color::rgb(0x0091_abb1),
        accent: Color::rgb(0x008d_e0d1),
        on_accent: Color::rgb(0x000b_1d28),
    };

    pub const LIGHT: Self = Self {
        background: Color::rgb(0x00ee_f5f3),
        sidebar: Color::rgb(0x00dc_e9e6),
        card: Color::rgb(0x00ff_ffff),
        active: Color::rgb(0x00cb_e5e0),
        line: Color::rgb(0x00c2_d6d2),
        text: Color::rgb(0x0012_303a),
        muted: Color::rgb(0x0040_606a),
        accent: Color::rgb(0x000b_645d),
        on_accent: Color::rgb(0x00f2_fbf9),
    };

    #[must_use]
    pub fn of(scheme: ColorScheme) -> Self {
        scheme.select(Self::DARK, Self::LIGHT)
    }

    #[must_use]
    pub fn tooltip_style(&self) -> TooltipStyle {
        TooltipStyle {
            text: body_text(self.text).size(12.sp()),
            background: self.sidebar,
            border: BorderStyle {
                color: self.line,
                width: constant!(NonNegativeDp::try_new(Dp::new(1.0))),
                radius: 6.dp(),
            },
            padding: Insets::xy(10.dp(), 7.dp()),
            gap: 8.dp(),
        }
    }
}

pub static TEAL_PALETTE: Local<TealPalette> =
    Local::following(|locals| TealPalette::of(locals.get(&COLOR_SCHEME)));

#[must_use]
pub fn body_text(color: Color) -> TextStyle {
    TextStyle::new(BODY, 14.sp(), color)
}

pub fn provide_teal_styles(
    ui: &mut Ui,
    theme: &Theme,
    interaction_style: fn(&TealPalette) -> InteractionStyle,
    children: impl FnOnce(&mut Ui),
) {
    theme.provide(ui, &TEAL_PALETTE, TealPalette::of, |ui| {
        let colors = ui.local(&TEAL_PALETTE);
        ui.provide(&TEXT_STYLE, body_text(colors.text), |ui| {
            ui.provide(&INTERACTION_STYLE, interaction_style(&colors), children);
        });
    });
}

#[cfg(test)]
mod tests;

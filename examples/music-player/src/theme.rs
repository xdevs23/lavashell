// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::*;
use lavashell_example_support::{DISPLAY, TealPalette};

pub fn title(color: Color, size: Sp) -> TextStyle {
    TextStyle::new(DISPLAY, size, color).weight(FontWeight::BOLD)
}

pub fn interaction_style(colors: &TealPalette) -> InteractionStyle {
    InteractionStyle {
        focus: Some(BorderStyle {
            brush: colors.accent.into(),
            width: constant!(NonNegativeDp::try_new(Dp::new(2.0))),
            radius: 5.dp(),
        }),
        placeholder: Some(colors.muted),
        caret: Some(colors.accent),
        selection: Some(colors.active),
        tooltip: Some(colors.tooltip_style()),
        ..Default::default()
    }
}

// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::*;
use lavashell_example_support::TealPalette;

pub(crate) fn interaction_style(colors: &TealPalette) -> InteractionStyle {
    InteractionStyle {
        focus: Some(BorderStyle {
            brush: colors.accent.into(),
            width: constant!(NonNegativeDp::try_new(Dp::new(2.0))),
            radius: 8.dp(),
        }),
        tooltip: Some(colors.tooltip_style()),
        ..InteractionStyle::default()
    }
}

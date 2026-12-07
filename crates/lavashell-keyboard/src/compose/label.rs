// SPDX-License-Identifier: GPL-3.0-only
use super::Scene;
use crate::look::LabelSizes;
use lavashell_core::prelude::*;

pub(super) fn fitted_label(ui: &mut Ui, scene: &Scene, label: &str, sizes: &LabelSizes, room: Dp) {
    let ink = scene.look.ink;
    let mut fitted = Deferred::from(false);
    for font in sizes.tried {
        let at_font_size = NodeRef::new();
        let fits = at_font_size
            .natural_width()
            .map(move |natural| natural <= room);
        let first_to_fit = fitted.zip(&fits).map(|(fitted, fits)| fits && !fitted);
        ui.text(
            label,
            Modifier::new()
                .node_ref(&at_font_size)
                .shown_when(first_to_fit)
                .text_style(scene.text(font, ink)),
        );
        fitted = fitted.zip(&fits).map(|(fitted, fits)| fitted || fits);
    }
    ui.text(
        label,
        Modifier::new()
            .shown_when(fitted.map(|fitted| !fitted))
            .text_style(scene.text(&sizes.fallback, ink))
            .max_lines(1),
    );
}

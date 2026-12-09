// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{Axis, Color, Size};
use lavashell_core::ui::{Align, IconOptions, Modifier, Ui};
use lavashell_core::units::Dp;
use lavashell_lucide::TRIANGLE_ALERT;

const BROKEN_BACKGROUND: Color = Color::rgb(0x000A_0C10);
const ALERT_AMBER: Color = Color::rgb(0x00F0_B429);
const ALERT_SIZE: Dp = Dp::new(20.0);
const ALERT_INSET: Dp = Dp::new(8.0);

pub(super) fn compose_broken_box(ui: &mut Ui, size: Size, modifier: Modifier) {
    let Ok(alert) = TRIANGLE_ALERT.icon();
    let container = modifier
        .size(size.width, size.height)
        .background(BROKEN_BACKGROUND)
        .padding(ALERT_INSET)
        .align_items(Align::End);
    ui.layout(Axis::Vertical, container, |ui| {
        let options = IconOptions {
            size: Some(ALERT_SIZE),
            ..IconOptions::default()
        };
        ui.icon(alert, options, Modifier::new().color(ALERT_AMBER));
    });
}

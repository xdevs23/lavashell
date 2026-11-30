// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::*;

const TOUCH_TARGET_SIZE: Dp = Dp::new(44.0);
const ICON_SIZE: Dp = Dp::new(16.0);
const ICON_PADDING: Dp = Dp::new((TOUCH_TARGET_SIZE.get() - ICON_SIZE.get()) / 2.0);
const CORNER_RADIUS: Dp = Dp::new(8.0);

pub fn touch_icon_button(
    ui: &mut Ui,
    icon: &'static Icon,
    modifier: Modifier,
    action: impl FnMut() + 'static,
) {
    let options = IconOptions {
        size: Some(ICON_SIZE),
        ..IconOptions::default()
    };
    let button = Modifier::new()
        .clip(CORNER_RADIUS)
        .then(modifier)
        .padding(ICON_PADDING);
    ui.icon_button(icon, options, button, action);
}

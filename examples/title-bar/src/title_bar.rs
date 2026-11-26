// SPDX-License-Identifier: GPL-3.0-only
use crate::window_button::{DecodedWindowButton, WindowButtons};
use crate::{CopyKey, Tag, copy};
use lavashell::prelude::*;
use lavashell_example_support::{DISPLAY, TEAL_PALETTE, Theme, ThemeSwitchColors};
use std::rc::Rc;

pub(crate) type ReportRefusal = Rc<dyn Fn(WindowRequestRefusal)>;

const TITLE_BAR_HEIGHT: Dp = Dp::new(44.0);
const ICON_SIZE: Dp = Dp::new(16.0);
const TOUCH_TARGET_SIZE: Dp = Dp::new(44.0);
const BUTTON_PADDING: Dp = Dp::new((TOUCH_TARGET_SIZE.get() - ICON_SIZE.get()) / 2.0);

pub(crate) fn compose(ui: &mut Ui, theme: &Theme, window_buttons: impl FnOnce(&mut Ui)) {
    let colors = ui.local(&TEAL_PALETTE);
    let bar = Modifier::new()
        .tag(Tag::TitleBar)
        .window_region(WindowRegion::Drag)
        .fill_max_width()
        .height(TITLE_BAR_HEIGHT)
        .align_items(Align::Center)
        .gap(12.dp())
        .background(colors.sidebar)
        .padding_xy(16.dp(), Dp::ZERO);
    ui.row(bar, |ui| {
        let title = Modifier::new()
            .font_family(DISPLAY)
            .font_weight(FontWeight::BOLD)
            .color(colors.text);
        ui.text(copy(CopyKey::Title), title);
        ui.space(Modifier::new());
        let switch = ThemeSwitchColors {
            ink: colors.muted,
            accent: colors.accent,
        };
        theme.switch(ui, switch);
        window_buttons(ui);
    });
}

pub(crate) fn compose_window_buttons(
    ui: &mut Ui,
    window: &WindowHandle,
    state: WindowState,
    buttons: &WindowButtons,
    report: &ReportRefusal,
) {
    ui.row(Modifier::new().gap(2.dp()), |ui| {
        for shown in buttons.shown_in(state) {
            button(ui, window, shown, report);
        }
    });
}

fn button(ui: &mut Ui, window: &WindowHandle, shown: DecodedWindowButton, report: &ReportRefusal) {
    let colors = ui.local(&TEAL_PALETTE);
    let (window, report) = (window.clone(), Rc::clone(report));
    let request = shown.button.request();
    let send = move || match window.request(request) {
        Ok(()) | Err(WindowRequestRefusal::WindowClosed) => {}
        Err(refusal @ WindowRequestRefusal::NotOffered(_)) => report(refusal),
    };
    let name = copy(shown.button.name());
    let control = Modifier::new()
        .tag(shown.button)
        .accessible_name(name)
        .tooltip(name)
        .color(colors.muted)
        .clip(8.dp())
        .padding(BUTTON_PADDING);
    let options = IconOptions {
        size: Some(ICON_SIZE),
        ..IconOptions::default()
    };
    ui.icon_button(shown.icon, options, control, send);
}

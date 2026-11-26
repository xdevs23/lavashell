// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod error;
mod frame;
mod tag;
mod theme;
mod title_bar;
mod window_button;

pub use error::Error;
pub use tag::Tag;
pub use window_button::WindowButton;

use lavashell::prelude::*;
use lavashell_example_support::{TEAL_PALETTE, Theme, provide_teal_styles};
use std::rc::Rc;
use title_bar::ReportRefusal;
use window_button::WindowButtons;

include!(concat!(env!("OUT_DIR"), "/copy.rs"));

pub const APP_ID: &str = "lavashell.title-bar";

pub const INITIAL_SIZE: Size = Size::new(Dp::new(640.0), Dp::new(360.0));

pub fn app(
    mut app: App,
    theme: &Theme,
    size: Size,
    report: impl Fn(WindowRequestRefusal) + 'static,
) -> Result<App, Error> {
    let buttons = WindowButtons::decode()?;
    let window = Window::new(copy(CopyKey::Title), APP_ID)
        .size(size.width, size.height)
        .transparent(true);
    let theme = theme.clone();
    let report: ReportRefusal = Rc::new(report);
    app.window(window, move |ui| compose(ui, &theme, &buttons, &report))?;
    Ok(app)
}

fn compose(ui: &mut Ui, theme: &Theme, buttons: &WindowButtons, report: &ReportRefusal) {
    provide_teal_styles(ui, theme, theme::interaction_style, |ui| {
        match ui.local(&WINDOW) {
            Some(window) => {
                let state = window.state();
                frame::compose(ui, state, |ui| {
                    compose_pane(ui, theme, |ui| {
                        title_bar::compose_window_buttons(ui, &window, state, buttons, report);
                    });
                });
            }
            None => compose_pane(ui, theme, |_| {}),
        }
    });
}

fn compose_pane(ui: &mut Ui, theme: &Theme, window_buttons: impl FnOnce(&mut Ui)) {
    let colors = ui.local(&TEAL_PALETTE);
    let pane = Modifier::new()
        .fill_max_width()
        .fill_max_height()
        .background(colors.background);
    ui.column(pane, |ui| title_bar::compose(ui, theme, window_buttons));
}

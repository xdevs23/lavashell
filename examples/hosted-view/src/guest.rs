// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use crate::{CopyKey, copy};
use lavashell::prelude::*;
use lavashell_example_support::{
    ExampleFonts, TEAL_PALETTE, TealPalette, Theme, ThemeChoice, icon,
};
use lavashell_hosting::{RefreshConfig, serve_hosted_view, serve_hosted_view_paced};
use lavashell_renderer::create_unregistered_fonts;
use lavashell_renderer::text::Shaper;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;

pub fn serve(refresh: Option<RefreshConfig>) -> Result<(), Error> {
    let stdin = io::stdin().as_fd().try_clone_to_owned();
    let socket = UnixStream::from(stdin.map_err(Error::TakeSocket)?);
    let system = create_unregistered_fonts(lavashell::system_fonts());
    let fonts = (ExampleFonts::locate()?)
        .register(system)
        .map_err(Error::RegisterFonts)?;
    let mut shaper = Shaper::new(&fonts).map_err(Error::LoadFonts)?;
    let theme = Theme::new(ThemeChoice::System)?;
    let plus = icon(&lavashell_lucide::PLUS)?;
    let view = View::new(PlatformFacts::default(), move |ui| {
        counter(ui, &theme, plus);
    });
    match refresh {
        Some(config) => serve_hosted_view_paced(socket, view, shaper.opening(), State::new(config)),
        None => serve_hosted_view(socket, view, shaper.opening()),
    }
    .map_err(Error::Serve)
}

fn counter(ui: &mut Ui, theme: &Theme, plus: &'static Icon) {
    theme.provide(ui, &TEAL_PALETTE, TealPalette::of, |ui| {
        let colors = ui.local(&TEAL_PALETTE);
        let count = ui.state("count", || 0_u32);
        let card = Modifier::new()
            .gap(16.dp())
            .align_items(Align::Center)
            .fill_max_width()
            .fill_max_height()
            .background(colors.card)
            .padding(24.dp());
        ui.column(card, |ui| {
            ui.text(
                copy(CopyKey::GuestHeading),
                Modifier::new().color(colors.muted),
            );
            ui.text(
                count.get().to_string(),
                Modifier::new().font_size(40.sp()).color(colors.text),
            );
            ui.icon_button(
                plus,
                IconOptions {
                    size: Some(24.dp()),
                    ..IconOptions::default()
                },
                Modifier::new()
                    .color(colors.on_accent)
                    .clip(24.dp())
                    .background(colors.accent)
                    .padding(12.dp()),
                count.action(|n| *n = n.saturating_add(1)),
            );
        });
    });
}

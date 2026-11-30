// SPDX-License-Identifier: GPL-3.0-only
use crate::pane_feed::app_fed_by;
use lavashell_actor::{Merge, MergeEffect, Receiver};
use lavashell_core::prelude::*;
use lavashell_renderer::DrawFailures;
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, SetupError};

#[derive(Clone, Debug, PartialEq)]
pub enum Pane {
    Empty,
    Whole(StreamImage),
    Grouped {
        image: StreamImage,
        opacity: f64,
        shift: Px,
    },
}

impl Merge for Pane {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Overwrites(())
    }
}

pub fn pane_app(
    size: Size,
    requested: Receiver<Pane>,
    delivered: impl Fn(DrawFailures) + 'static,
) -> Result<App, SetupError> {
    let shown = State::new(Pane::Empty);
    let composed = shown.clone();
    let window = Window::new("Stream round trip", "org.lavashell.surfacestream")
        .size(size.width, size.height);
    app_fed_by(requested, shown, window, delivered, move |ui| {
        compose(ui, &composed, size);
    })
}

fn compose(ui: &mut Ui, shown: &State<Pane>, size: Size) {
    let whole = Rect::from_size(size);
    let draw = move |image: StreamImage| {
        move |drawing: &mut Drawing<'_>| drawing.stream_image(&image, whole, ImageFit::Stretch)
    };
    match shown.get() {
        Pane::Empty => {}
        Pane::Whole(image) => ui.canvas(size, Modifier::new(), draw(image)),
        Pane::Grouped {
            image,
            opacity,
            shift,
        } => {
            let black = Modifier::new()
                .size(size.width, size.height)
                .background(Color::rgb(0x00_0000));
            ui.layout(Arrangement::Overlay, black, |ui| {
                let shift = ui.viewport().density.to_dp(shift);
                let moved = Modifier::new().opacity(opacity).offset(shift, Dp::ZERO);
                ui.canvas(size, moved, draw(image));
            });
        }
    }
}

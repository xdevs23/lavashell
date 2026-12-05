// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Easing, Tween};
use crate::geometry::Axis;
use std::time::Duration;

pub(super) fn linear(ms: u64) -> Tween {
    Tween::new(Duration::from_millis(ms))
        .easing(Easing::Linear)
        .preserve_velocity(false)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Boundary {
    Component,
    Plain,
}

pub(super) fn held_in(
    ui: &mut Ui,
    boundary: Boundary,
    root: Modifier,
    content: impl Fn(&mut Ui) + 'static,
) {
    match boundary {
        Boundary::Component => ui.scoped("holder", root, move |ui| {
            ui.layout(Axis::Vertical, Modifier::new(), &content);
        }),
        Boundary::Plain => ui.layout(Axis::Vertical, root, move |ui| {
            ui.layout(Axis::Vertical, Modifier::new(), &content);
        }),
    }
}

pub(super) fn grower(ui: &mut Ui, grown: &State<Dp>) {
    let grown = grown.clone();
    ui.scoped("grower", Modifier::new(), move |ui| {
        ui.spacer(10.dp(), grown.get(), Modifier::new());
    });
}

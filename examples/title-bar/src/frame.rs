// SPDX-License-Identifier: GPL-3.0-only
use lavashell::prelude::*;

const RESIZE_MARGIN: Dp = Dp::new(8.0);
const CORNER_RADIUS: Dp = Dp::new(12.0);

pub(crate) fn compose(ui: &mut Ui, state: WindowState, content: impl FnOnce(&mut Ui)) {
    let free = free_edges(state);
    let resizable = if state.capabilities.resize() {
        free
    } else {
        Edges::default()
    };
    let filling = Modifier::new().fill_max_width().fill_max_height();
    let bands = resize_bands(resizable);
    let frame = filling
        .clone()
        .insets(bands)
        .window_region(WindowRegion::Frame);
    ui.column(frame, |ui| {
        ui.column(filling.clip(rounded_corners(free)), content);
    });
}

fn free_edges(state: WindowState) -> Edges {
    let held = if state.maximized || state.fullscreen {
        Edges::all()
    } else {
        state.tiled
    };
    (Edge::ALL.into_iter())
        .filter(|&edge| !held.contains(edge))
        .collect()
}

fn resize_bands(resizable: Edges) -> Insets {
    let band = |edge| {
        if resizable.contains(edge) {
            RESIZE_MARGIN
        } else {
            Dp::ZERO
        }
    };
    Insets {
        top: band(Edge::Top),
        right: band(Edge::Right),
        bottom: band(Edge::Bottom),
        left: band(Edge::Left),
    }
}

fn rounded_corners(free: Edges) -> Corners {
    let radius = |vertical, horizontal| {
        if free.contains(vertical) && free.contains(horizontal) {
            CORNER_RADIUS
        } else {
            Dp::ZERO
        }
    };
    Corners::new(
        radius(Edge::Top, Edge::Left),
        radius(Edge::Top, Edge::Right),
        radius(Edge::Bottom, Edge::Right),
        radius(Edge::Bottom, Edge::Left),
    )
}

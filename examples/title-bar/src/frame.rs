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
    ui.column(Modifier::new().fill_max_width().fill_max_height(), |ui| {
        compose_resize_row(
            ui,
            [ResizeEdge::TopLeft, ResizeEdge::Top, ResizeEdge::TopRight],
            resizable,
        );
        ui.row(Modifier::new().fill_max_width().weight(1.0), |ui| {
            compose_resize_handle(ui, ResizeEdge::Left, resizable);
            let rounded = Modifier::new()
                .fill_max_height()
                .weight(1.0)
                .clip(rounded_corners(free));
            ui.column(rounded, content);
            compose_resize_handle(ui, ResizeEdge::Right, resizable);
        });
        compose_resize_row(
            ui,
            [
                ResizeEdge::BottomLeft,
                ResizeEdge::Bottom,
                ResizeEdge::BottomRight,
            ],
            resizable,
        );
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

fn rounded_corners(free: Edges) -> Corners {
    let radius = |corner| {
        if lies_on(corner, free) {
            CORNER_RADIUS
        } else {
            Dp::ZERO
        }
    };
    Corners::new(
        radius(ResizeEdge::TopLeft),
        radius(ResizeEdge::TopRight),
        radius(ResizeEdge::BottomRight),
        radius(ResizeEdge::BottomLeft),
    )
}

fn compose_resize_row(ui: &mut Ui, edges: [ResizeEdge; 3], resizable: Edges) {
    ui.row(Modifier::new().fill_max_width(), |ui| {
        for edge in edges {
            compose_resize_handle(ui, edge, resizable);
        }
    });
}

fn compose_resize_handle(ui: &mut Ui, edge: ResizeEdge, resizable: Edges) {
    let margin = |side: Option<Edge>| match side {
        Some(side) if resizable.contains(side) => RESIZE_MARGIN,
        _ => Dp::ZERO,
    };
    let (vertical, horizontal) = (vertical_side(edge), horizontal_side(edge));
    let stretch = match (vertical, horizontal) {
        (Some(_), None) => Modifier::new().weight(1.0),
        (None, Some(_)) => Modifier::new().fill_max_height(),
        _ => Modifier::new(),
    };
    let handle = if lies_on(edge, resizable) {
        stretch.window_region(WindowRegion::Resize(edge))
    } else {
        stretch
    };
    ui.spacer(margin(horizontal), margin(vertical), handle);
}

fn lies_on(edge: ResizeEdge, edges: Edges) -> bool {
    [vertical_side(edge), horizontal_side(edge)]
        .into_iter()
        .flatten()
        .all(|side| edges.contains(side))
}

const fn vertical_side(edge: ResizeEdge) -> Option<Edge> {
    match edge {
        ResizeEdge::TopLeft | ResizeEdge::Top | ResizeEdge::TopRight => Some(Edge::Top),
        ResizeEdge::BottomLeft | ResizeEdge::Bottom | ResizeEdge::BottomRight => Some(Edge::Bottom),
        ResizeEdge::Left | ResizeEdge::Right => None,
    }
}

const fn horizontal_side(edge: ResizeEdge) -> Option<Edge> {
    match edge {
        ResizeEdge::TopLeft | ResizeEdge::Left | ResizeEdge::BottomLeft => Some(Edge::Left),
        ResizeEdge::TopRight | ResizeEdge::Right | ResizeEdge::BottomRight => Some(Edge::Right),
        ResizeEdge::Top | ResizeEdge::Bottom => None,
    }
}

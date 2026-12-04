// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::units::Dp;
use lavashell_enum_values::FlagSet;

#[test]
fn a_set_offers_by_name_only_the_flags_it_was_built_from() {
    let tiled = Edges::new([Edge::Left, Edge::Top]);
    let sides = [tiled.top(), tiled.right(), tiled.bottom(), tiled.left()];
    assert_eq!(sides, [true, false, false, true]);
    let offered = WindowCapabilities::new([WindowControl::WindowMenu]);
    let controls = [
        offered.maximize(),
        offered.minimize(),
        offered.fullscreen(),
        offered.window_menu(),
        offered.move_(),
    ];
    assert_eq!(controls, [false, false, false, true, false]);
    assert!(Edges::all().bottom());
    assert!(Edges::default().is_empty());
}

#[test]
fn a_set_prints_the_names_of_its_flags() {
    let offered = WindowCapabilities::new([WindowControl::Fullscreen, WindowControl::Maximize]);
    assert_eq!(format!("{offered:?}"), "{Maximize, Fullscreen}");
    assert_eq!(format!("{:?}", Edges::default()), "{}");
}

#[test]
fn a_handle_sends_only_requests_for_the_controls_the_compositor_offers() {
    let queue = WindowRequestQueue::default();
    let state = WindowState {
        capabilities: WindowCapabilities::new([WindowControl::Maximize, WindowControl::WindowMenu]),
        ..WindowState::default()
    };
    let window = queue.handle(state, None);
    let menu = WindowRequest::ShowMenu(Point::new(Dp::new(212.0), Dp::new(23.0)));
    let answers = [
        WindowRequest::SetMaximized(true),
        WindowRequest::Minimize,
        WindowRequest::SetFullscreen(true),
        menu,
    ]
    .map(|request| window.request(request));
    let not_offered = |control| Err(WindowRequestRefusal::NotOffered(control));
    assert_eq!(
        answers,
        [
            Ok(()),
            not_offered(WindowControl::Minimize),
            not_offered(WindowControl::Fullscreen),
            Ok(()),
        ]
    );
    assert_eq!(queue.take(), [WindowRequest::SetMaximized(true), menu]);
}

#[test]
fn a_handle_sends_a_close_while_the_compositor_offers_no_control() {
    let queue = WindowRequestQueue::default();
    let window = queue.handle(WindowState::default(), None);
    assert_eq!(window.request(WindowRequest::Close), Ok(()));
    assert_eq!(queue.take(), [WindowRequest::Close]);
}

#[test]
fn a_handle_refuses_requests_once_it_sent_a_close() {
    let queue = WindowRequestQueue::default();
    let maximizable = WindowState {
        capabilities: WindowCapabilities::new([WindowControl::Maximize]),
        ..WindowState::default()
    };
    let window = queue.handle(maximizable, None);
    let answers = [
        WindowRequest::Close,
        WindowRequest::SetMaximized(true),
        WindowRequest::Close,
    ]
    .map(|request| window.request(request));
    let closed = Err(WindowRequestRefusal::WindowClosed);
    assert_eq!(answers, [Ok(()), closed, closed]);
    assert_eq!(queue.take(), [WindowRequest::Close]);
}

#[test]
fn a_handle_refuses_requests_once_its_window_closed() {
    let queue = WindowRequestQueue::default();
    let offering_all = WindowState {
        capabilities: WindowCapabilities::all(),
        ..WindowState::default()
    };
    let window = queue.handle(offering_all, None);
    drop(queue);
    assert_eq!(
        window.request(WindowRequest::Minimize),
        Err(WindowRequestRefusal::WindowClosed)
    );
}

#[test]
fn a_window_floats_only_while_neither_maximized_nor_fullscreen_nor_tiled() {
    let floating = WindowState::default();
    let maximized = WindowState {
        maximized: true,
        ..floating
    };
    let fullscreen = WindowState {
        fullscreen: true,
        ..floating
    };
    let tiled = WindowState {
        tiled: Edges::new([Edge::Right]),
        ..floating
    };
    let suspended = WindowState {
        suspended: true,
        capabilities: WindowCapabilities::all(),
        ..floating
    };
    let floats = [floating, maximized, fullscreen, tiled, suspended].map(WindowState::floating);
    assert_eq!(floats, [true, false, false, false, true]);
}

#[test]
fn a_window_holds_every_edge_while_maximized_or_fullscreen_and_each_tiled_edge_otherwise() {
    let floating = WindowState::default();
    let maximized = WindowState {
        maximized: true,
        tiled: Edges::new([Edge::Left]),
        ..floating
    };
    let fullscreen = WindowState {
        fullscreen: true,
        ..floating
    };
    let tiled = WindowState {
        tiled: Edges::new([Edge::Left, Edge::Top]),
        ..floating
    };
    let free = [floating, maximized, fullscreen, tiled].map(WindowState::free_edges);
    assert_eq!(
        free,
        [
            Edges::all(),
            Edges::default(),
            Edges::default(),
            Edges::new([Edge::Right, Edge::Bottom]),
        ]
    );
}
